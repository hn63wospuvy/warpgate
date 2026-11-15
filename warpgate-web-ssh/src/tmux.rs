//! Background shells: each web SSH shell of a persistent session runs inside tmux on the
//! target, on a dedicated socket (`tmux -L warpgate`), so it survives the browser going
//! away, the Warpgate → target connection dropping and Warpgate restarting. A later
//! session re-attaches to the user's detached shells.
//!
//! When the target has no usable tmux, a bundled static build can be installed (with the
//! user's consent) into `~/.local/share/warpgate/tmux` — no root, no package manager.

use std::io::Read;

use serde::Serialize;
use uuid::Uuid;

/// The tmux server socket name (`-L`), separate from the user's own tmux
const SOCKET: &str = "warpgate";
/// Where the bundled tmux is installed, relative to `$HOME`
const INSTALL_PATH: &str = ".local/share/warpgate/tmux";
/// Scrollback lines replayed into a new browser tab that attaches to an existing shell
const REPLAY_HISTORY_LINES: u32 = 5000;

static TMUX_AMD64: &[u8] = include_bytes!("../assets/tmux/tmux.linux-amd64.stripped.gz");
static TMUX_ARM64: &[u8] = include_bytes!("../assets/tmux/tmux.linux-arm64.stripped.gz");

/// The bundled tmux for a `uname -s` / `uname -m` pair, gzipped
fn bundled_binary(os: &str, arch: &str) -> Option<&'static [u8]> {
    if os != "Linux" {
        return None;
    }
    match arch {
        "x86_64" | "amd64" => Some(TMUX_AMD64),
        "aarch64" | "arm64" | "armv8l" => Some(TMUX_ARM64),
        _ => None,
    }
}

pub fn decompress(gz: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(gz.len() * 3);
    flate2::read::GzDecoder::new(gz).read_to_end(&mut out)?;
    Ok(out)
}

/// Quote for POSIX sh
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Run a script with `sh` whatever the user's login shell is (fish, nu…)
pub fn wrap_sh(script: &str) -> String {
    format!("sh -c {}", sh_quote(script))
}

/// Every tmux session Warpgate creates is named `wg-<workspace>-<shell>`
const NAME_PREFIX: &str = "wg-";

/// The shells of a workspace session are the tmux sessions named with this prefix
pub fn session_prefix(workspace_id: Uuid) -> String {
    let id = workspace_id.simple().to_string();
    format!("{NAME_PREFIX}{}-", &id[..16])
}

pub fn new_session_name(workspace_id: Uuid) -> String {
    let id = Uuid::new_v4().simple().to_string();
    format!("{}{}", session_prefix(workspace_id), &id[..8])
}

/// A shell name from the browser: must belong to the workspace and be plain enough to quote
pub fn is_valid_session_name(name: &str, workspace_id: Uuid) -> bool {
    name.starts_with(&session_prefix(workspace_id))
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TmuxSessionInfo {
    pub name: String,
    /// A client (another browser, a terminal) is attached right now
    pub attached: bool,
    /// Unix seconds
    pub created: u64,
    /// The active pane's title (often `user@host:cwd` or the running program)
    pub title: String,
}

/// What the target has, from [`probe_command`]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probe {
    pub tmux: Option<String>,
    pub version: Option<String>,
    pub os: String,
    pub arch: String,
    pub sessions: Vec<TmuxSessionInfo>,
}

impl Probe {
    /// A bundled build exists for this target
    pub fn installable(&self) -> bool {
        bundled_binary(&self.os, &self.arch).is_some()
    }

    pub fn bundled_binary(&self) -> Option<&'static [u8]> {
        bundled_binary(&self.os, &self.arch)
    }
}

/// Finds a usable tmux (3.0+; the bundled one first, as a server started by one build
/// can't be driven by another) and lists the shells Warpgate created there.
pub fn probe_command() -> String {
    wrap_sh(&format!(
        r#"T=
for c in "$HOME/{INSTALL_PATH}" "$(command -v tmux 2>/dev/null)"; do
  [ -n "$c" ] && [ -x "$c" ] || continue
  v=$("$c" -V 2>/dev/null) || continue
  case "$v" in "tmux 0."*|"tmux 1."*|"tmux 2."*) continue;; esac
  T=$c; echo "tmux=$c"; echo "version=$v"; break
done
echo "os=$(uname -s)"
echo "arch=$(uname -m)"
if [ -n "$T" ]; then
  "$T" -L {SOCKET} list-sessions -F 'session=#{{session_name}}|#{{session_attached}}|#{{session_created}}|#{{pane_title}}' 2>/dev/null | grep '^session={NAME_PREFIX}'
fi
true"#
    ))
}

pub fn parse_probe(output: &str) -> Probe {
    let mut probe = Probe::default();
    for line in output.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "tmux" => probe.tmux = Some(value.to_owned()),
            "version" => probe.version = Some(value.to_owned()),
            "os" => value.trim().clone_into(&mut probe.os),
            "arch" => value.trim().clone_into(&mut probe.arch),
            "session" => {
                // tmux prints control characters (tabs too) as `_`, so `|` it is;
                // only the title, last, can contain one
                let mut parts = value.splitn(4, '|');
                let name = parts.next().unwrap_or_default();
                if !name.starts_with(NAME_PREFIX) {
                    continue;
                }
                probe.sessions.push(TmuxSessionInfo {
                    name: name.to_owned(),
                    attached: parts.next().is_some_and(|n| n.trim() != "0"),
                    created: parts
                        .next()
                        .and_then(|n| n.trim().parse().ok())
                        .unwrap_or_default(),
                    title: parts.next().unwrap_or_default().to_owned(),
                });
            }
            _ => {}
        }
    }
    probe.sessions.sort_by_key(|s| s.created);
    probe
}

/// Writes the binary from stdin into place and prints its version
pub fn install_command() -> String {
    wrap_sh(&format!(
        r#"set -e
mkdir -p "$(dirname "$HOME/{INSTALL_PATH}")"
cat > "$HOME/{INSTALL_PATH}.part"
chmod 755 "$HOME/{INSTALL_PATH}.part"
mv -f "$HOME/{INSTALL_PATH}.part" "$HOME/{INSTALL_PATH}"
"$HOME/{INSTALL_PATH}" -V"#
    ))
}

/// Server options, applied whenever a shell is created: the browser terminal does the
/// scrolling (no alternate screen, so output lands in its scrollback) and there is no
/// status line; the user's own ~/.tmux.conf is not read.
const SERVER_OPTIONS: &[&str] = &[
    "set -g status off",
    "set -g history-limit 50000",
    "set -g escape-time 10",
    "set -g focus-events on",
    "set -g set-titles on",
    "set -g set-titles-string '#T'",
    "set -g default-terminal screen-256color",
    "set -g window-size latest",
    "set -g terminal-overrides 'xterm*:smcup@:rmcup@'",
    // tmux 3.2+; last, as a failing command ends the sequence
    "set -as terminal-features 'xterm*:RGB'",
];

/// The command of a shell channel (run with a PTY): attach to the shell `name`, creating
/// it if needed. A shell that already exists first has its scrollback printed, pushed up
/// into the browser's scrollback by a screenful of newlines before tmux redraws.
pub fn attach_command(
    tmux: &str,
    name: &str,
    create: bool,
    cols: u32,
    rows: u32,
    read_only: bool,
) -> String {
    let options = SERVER_OPTIONS
        .iter()
        .map(|option| format!(r" \; {option}"))
        .collect::<String>();
    let cols = cols.clamp(10, 1000);
    let rows = rows.clamp(5, 500);
    let padding = "\\n".repeat(rows as usize);
    wrap_sh(&format!(
        r#"T={tmux}; N={name}
if "$T" -L {SOCKET} has-session -t "=$N" 2>/dev/null; then
  H=$("$T" -L {SOCKET} capture-pane -p -e -J -S -{REPLAY_HISTORY_LINES} -E -1 -t "=$N:" 2>/dev/null)
  if [ -n "$H" ]; then printf '%s\n' "$H"; printf '{padding}'; fi
elif [ {create} = 1 ]; then
  "$T" -L {SOCKET} -f /dev/null new-session -d -s "$N" -x {cols} -y {rows}{options} 2>/dev/null
else
  echo "This shell has ended."; exit 1
fi
exec "$T" -L {SOCKET} attach-session{attach_flags} -t "=$N""#,
        tmux = sh_quote(tmux),
        name = sh_quote(name),
        create = u8::from(create),
        // a viewer can't type, nor shrink the window for everyone else
        attach_flags = if read_only { " -r -f ignore-size" } else { "" },
    ))
}

/// Ends every shell of a workspace session
pub fn kill_prefix_command(tmux: &str, prefix: &str) -> String {
    wrap_sh(&format!(
        r#"T={tmux}
"$T" -L {SOCKET} list-sessions -F '#{{session_name}}' 2>/dev/null | while read -r n; do
  case "$n" in {prefix}*) "$T" -L {SOCKET} kill-session -t "=$n" 2>/dev/null;; esac
done
true"#,
        tmux = sh_quote(tmux),
        prefix = sh_quote(prefix),
    ))
}

pub fn kill_command(tmux: &str, names: &[String]) -> String {
    let names = names
        .iter()
        .map(|n| sh_quote(n))
        .collect::<Vec<_>>()
        .join(" ");
    wrap_sh(&format!(
        r#"T={tmux}
for n in {names}; do "$T" -L {SOCKET} kill-session -t "=$n" 2>/dev/null; done
true"#,
        tmux = sh_quote(tmux),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("a'b"), r"'a'\''b'");
        assert_eq!(wrap_sh("echo 'x'"), r"sh -c 'echo '\''x'\'''");
    }

    #[test]
    fn shell_names_are_scoped_to_the_workspace() {
        let ws = Uuid::new_v4();
        let name = new_session_name(ws);
        assert!(name.starts_with(&session_prefix(ws)));
        assert!(is_valid_session_name(&name, ws));
        assert!(!is_valid_session_name(&name, Uuid::new_v4()));
        assert!(!is_valid_session_name(
            &format!("{}12;rm", session_prefix(ws)),
            ws
        ));
    }

    #[test]
    fn parses_probe_output() {
        let probe = parse_probe(
            "tmux=/usr/bin/tmux\nversion=tmux 3.4\nos=Linux\narch=x86_64\n\
             session=wg-john-bbbb|0|200|vim\n\
             session=wg-john-aaaa|1|100|john@host: a|b\n\
             session=mine|0|50|x\n",
        );
        assert_eq!(probe.tmux.as_deref(), Some("/usr/bin/tmux"));
        assert_eq!(probe.version.as_deref(), Some("tmux 3.4"));
        assert!(probe.installable());
        assert_eq!(
            probe
                .sessions
                .iter()
                .map(|s| (s.name.as_str(), s.attached))
                .collect::<Vec<_>>(),
            vec![("wg-john-aaaa", true), ("wg-john-bbbb", false)]
        );
        assert_eq!(probe.sessions[0].title, "john@host: a|b");
    }

    #[test]
    fn nothing_installable_off_linux() {
        let probe = parse_probe("os=Darwin\narch=arm64\n");
        assert!(probe.tmux.is_none());
        assert!(!probe.installable());
    }

    #[test]
    fn bundled_binaries_decompress() {
        for gz in [TMUX_AMD64, TMUX_ARM64] {
            let binary = decompress(gz).unwrap();
            assert_eq!(&binary[..4], b"\x7fELF");
        }
    }

    /// Runs the generated scripts against the host's sh with the bundled tmux.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn scripts_run_under_sh() {
        use std::process::Command;
        let dir = std::env::temp_dir().join(format!("wg-tmux-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = |cmd: &str| {
            let out = Command::new("sh")
                .arg("-c")
                .arg(cmd)
                .env("HOME", &dir)
                .env("TMUX_TMPDIR", &dir)
                .env("PATH", "/usr/bin:/bin")
                .env_remove("TMUX")
                .stdin(std::process::Stdio::piped())
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };

        let binary = dir.join(INSTALL_PATH);
        std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
        std::fs::write(&binary, decompress(TMUX_AMD64).unwrap()).unwrap();
        std::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();

        let probe = parse_probe(&sh(&probe_command()));
        let tmux = probe.tmux.clone().unwrap();
        assert_eq!(tmux, binary.to_string_lossy());
        assert!(probe.sessions.is_empty());

        // two shells of one workspace session and one of another
        let ws = Uuid::new_v4();
        let other = Uuid::new_v4();
        let names = [
            new_session_name(ws),
            new_session_name(ws),
            new_session_name(other),
        ];
        for name in &names {
            sh(&wrap_sh(&format!(
                "{} -L {SOCKET} -f /dev/null new-session -d -s {}",
                sh_quote(&tmux),
                sh_quote(name)
            )));
        }
        let probe = parse_probe(&sh(&probe_command()));
        let mut found: Vec<_> = probe.sessions.iter().map(|s| s.name.clone()).collect();
        found.sort();
        let mut expected = names.to_vec();
        expected.sort();
        assert_eq!(found, expected);
        assert!(probe.sessions.iter().all(|s| !s.attached && s.created > 0));

        sh(&kill_command(&tmux, std::slice::from_ref(&names[0])));
        assert_eq!(parse_probe(&sh(&probe_command())).sessions.len(), 2);

        sh(&kill_prefix_command(&tmux, &session_prefix(ws)));
        let probe = parse_probe(&sh(&probe_command()));
        assert_eq!(
            probe.sessions.iter().map(|s| &s.name).collect::<Vec<_>>(),
            vec![&names[2]]
        );
        sh(&kill_prefix_command(&tmux, NAME_PREFIX));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
