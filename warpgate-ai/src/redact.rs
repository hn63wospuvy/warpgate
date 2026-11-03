//! Best-effort removal of secrets from terminal text before it leaves for an
//! AI provider.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};

pub const REDACTED: &str = "[REDACTED]";

struct Rule {
    re: Regex,
    replace: fn(&Captures<'_>) -> String,
}

fn rule(pattern: &str, replace: fn(&Captures<'_>) -> String) -> Option<Rule> {
    match Regex::new(pattern) {
        Ok(re) => Some(Rule { re, replace }),
        Err(error) => {
            tracing::error!(%error, "Invalid redaction pattern");
            None
        }
    }
}

fn group<'a>(caps: &'a Captures<'_>, name: &str) -> &'a str {
    caps.name(name).map_or("", |m| m.as_str())
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    [
        // PEM private keys, also when the END line was cut off
        rule(
            r"-----BEGIN (?P<kind>[A-Z0-9 ]*PRIVATE KEY)-----(?s:.*?)(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)",
            |caps| {
                let kind = group(caps, "kind");
                format!("-----BEGIN {kind}-----\n{REDACTED}\n-----END {kind}-----")
            },
        ),
        // Credential-bearing headers, to the end of the line
        rule(
            r#"(?im)\b(?P<h>(?:proxy-)?authorization|x-api-key|api-key|x-auth-token|cookie|set-cookie|x-vault-token|private-token)(?P<sep>"?\s*:\s*)(?P<v>[^\r\n"']+)"#,
            |caps| format!("{}{}{REDACTED}", group(caps, "h"), group(caps, "sep")),
        ),
        // Passwords in URLs
        rule(
            r"(?P<pre>\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s:/@]+:)(?P<v>[^\s@/]+)@",
            |caps| format!("{}{REDACTED}@", group(caps, "pre")),
        ),
        // key=value / key: value pairs with a secret-sounding key
        rule(
            r#"(?i)(?P<k>[A-Za-z0-9_.-]*(?:password|passwd|passphrase|secret|token|api[_-]?key|apikey|access[_-]?key|private[_-]?key|auth[_-]?key|client[_-]?secret|credentials?)[A-Za-z0-9_.-]*)(?P<sep>["']?\s*=\s*|["']?\s*:\s+|["']\s*:\s*)(?P<v>"[^"\r\n]*"|'[^'\r\n]*'|[^\s&;,'"]+)"#,
            |caps| {
                let value = group(caps, "v");
                let quote = value
                    .chars()
                    .next()
                    .filter(|c| *c == '"' || *c == '\'');
                let replacement = if value.trim_matches(['"', '\'']).is_empty() {
                    value.to_owned()
                } else if let Some(q) = quote {
                    format!("{q}{REDACTED}{q}")
                } else {
                    REDACTED.to_owned()
                };
                format!("{}{}{replacement}", group(caps, "k"), group(caps, "sep"))
            },
        ),
        // Command line flags: --password x, --token=x, -p'x' is left alone (ambiguous)
        rule(
            r#"(?i)(?P<f>--?(?:password|passwd|pass|secret|token|api-key|apikey|access-key|secret-key|client-secret)(?:\s+|=))(?P<v>"[^"\r\n]*"|'[^'\r\n]*'|[^\s"']+)"#,
            |caps| format!("{}{REDACTED}", group(caps, "f")),
        ),
        // MySQL-style -pSECRET
        rule(
            r"(?P<pre>\b(?:mysql|mysqldump|mysqladmin|mariadb)\b[^\n|;]*?\s-p)(?P<v>[^\s-][^\s]*)",
            |caps| format!("{}{REDACTED}", group(caps, "pre")),
        ),
        // AWS access key ids
        rule(
            r"\b(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA|ANVA|AIPA|ABIA|ACCA)[A-Z0-9]{16}\b",
            |_| REDACTED.to_owned(),
        ),
        // Well-known token formats
        rule(
            r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|glpat-[A-Za-z0-9_-]{20,}|xox[abposr]-[A-Za-z0-9-]{10,}|sk-ant-[A-Za-z0-9_-]{20,}|sk-(?:proj-)?[A-Za-z0-9_-]{20,}|sk_live_[A-Za-z0-9]{16,}|rk_live_[A-Za-z0-9]{16,}|AIza[0-9A-Za-z_-]{35}|hvs\.[A-Za-z0-9_-]{20,}|npm_[A-Za-z0-9]{30,})\b",
            |_| REDACTED.to_owned(),
        ),
        // JSON web tokens
        rule(
            r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
            |_| REDACTED.to_owned(),
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
});

/// A `key`/`secret`/`token` keyword followed shortly by a long random-looking string
static KEYWORD_THEN_BLOB: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:key|secret|token|password|bearer)\b[^\n]{0,24}?(?P<v>[A-Za-z0-9+/=_-]{20,})",
    )
    .ok()
});

/// Shannon entropy in bits per character
fn entropy(s: &str) -> f64 {
    let mut counts = std::collections::HashMap::<char, usize>::new();
    for c in s.chars() {
        *counts.entry(c).or_default() += 1;
    }
    #[allow(clippy::cast_precision_loss)]
    let len = s.chars().count() as f64;
    counts
        .values()
        .map(|&n| {
            #[allow(clippy::cast_precision_loss)]
            let p = n as f64 / len;
            -p * p.log2()
        })
        .sum()
}

fn looks_random(s: &str) -> bool {
    let classes = [
        s.chars().any(|c| c.is_ascii_lowercase()),
        s.chars().any(|c| c.is_ascii_uppercase()),
        s.chars().any(|c| c.is_ascii_digit()),
    ]
    .iter()
    .filter(|x| **x)
    .count();
    // hex digests (lowercase + digits) are random too
    classes >= 2 && entropy(s) >= 3.5 && s != REDACTED
}

/// Replaces secrets in `text` with [`REDACTED`]
pub fn redact(text: &str) -> String {
    let mut out: Cow<'_, str> = Cow::Borrowed(text);
    for rule in RULES.iter() {
        if rule.re.is_match(&out) {
            out = Cow::Owned(rule.re.replace_all(&out, rule.replace).into_owned());
        }
    }
    if let Some(re) = KEYWORD_THEN_BLOB.as_ref() {
        let replaced = re.replace_all(&out, |caps: &Captures<'_>| {
            let whole = caps.get(0).map_or("", |m| m.as_str());
            let Some(value) = caps.name("v") else {
                return whole.to_owned();
            };
            if !looks_random(value.as_str()) {
                return whole.to_owned();
            }
            let start = value.start() - caps.get(0).map_or(0, |m| m.start());
            format!("{}{REDACTED}", whole.get(..start).unwrap_or(""))
        });
        out = Cow::Owned(replaced.into_owned());
    }
    out.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn redacted(input: &str) -> String {
        let out = redact(input);
        assert!(out.contains(REDACTED), "not redacted: {input} -> {out}");
        out
    }

    #[track_caller]
    fn kept(input: &str) {
        assert_eq!(redact(input), input);
    }

    #[test]
    fn private_keys() {
        let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\nQyNTUxOQ==\n-----END OPENSSH PRIVATE KEY-----";
        let out = redacted(&format!("$ cat id\n{key}\n$ "));
        assert!(!out.contains("b3BlbnNz"));
        assert!(out.contains("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(out.ends_with("-----END OPENSSH PRIVATE KEY-----\n$ "));

        let cut = redacted("-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA1234\nabcd");
        assert!(!cut.contains("MIIE"));

        kept("-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----");
        kept("-----BEGIN PUBLIC KEY-----\nMIIB\n-----END PUBLIC KEY-----");
    }

    #[test]
    fn key_value_pairs() {
        let out = redacted("DB_PASSWORD=hunter2 OTHER=1");
        assert_eq!(out, "DB_PASSWORD=[REDACTED] OTHER=1");
        assert_eq!(redact("password: hunter2"), "password: [REDACTED]");
        assert_eq!(
            redact(r#"{"password": "hunter2", "user": "bob"}"#),
            r#"{"password": "[REDACTED]", "user": "bob"}"#
        );
        assert_eq!(redact("token='abc def'"), "token='[REDACTED]'");
        assert_eq!(
            redact("https://x/cb?code=1&access_token=abc123&x=1"),
            "https://x/cb?code=1&access_token=[REDACTED]&x=1"
        );
        assert_eq!(
            redact("client_secret = s3cr3t"),
            "client_secret = [REDACTED]"
        );
        assert_eq!(
            redact("aws_secret_access_key = wJalrXUtnFEMI/K7MDENG"),
            "aws_secret_access_key = [REDACTED]"
        );
    }

    #[test]
    fn headers() {
        assert_eq!(
            redact("curl -H 'Authorization: Bearer abc.def' https://x"),
            "curl -H 'Authorization: [REDACTED]' https://x"
        );
        assert_eq!(
            redact("authorization: Basic dXNlcjpwYXNz\nnext line"),
            "authorization: [REDACTED]\nnext line"
        );
        assert_eq!(redact("Cookie: session=abc"), "Cookie: [REDACTED]");
        redacted("X-Api-Key: 123");
    }

    #[test]
    fn urls_and_flags() {
        assert_eq!(
            redact("postgres://app:s3cret@db:5432/app"),
            "postgres://app:[REDACTED]@db:5432/app"
        );
        assert_eq!(redact("--password hunter2 -v"), "--password [REDACTED] -v");
        assert_eq!(
            redact("vault login -token=abc"),
            "vault login -token=[REDACTED]"
        );
        assert_eq!(
            redact("mysql -u root -phunter2 app"),
            "mysql -u root -p[REDACTED] app"
        );
        kept("mysql -u root -p app");
    }

    #[test]
    fn cloud_keys_and_tokens() {
        assert_eq!(
            redact("export AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE"),
            "export AWS_ACCESS_KEY_ID=[REDACTED]"
        );
        assert_eq!(redact("id AKIAIOSFODNN7EXAMPLE here"), "id [REDACTED] here");
        redacted("ghp_abcdefghijklmnopqrstuvwxyz0123456789");
        redacted("sk-ant-api03-abcdefghijklmnopqrstuvwxyz");
        redacted("OPENAI=sk-proj-abcdefghijklmnopqrstuv");
        redacted(
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
        );
    }

    #[test]
    fn high_entropy_strings_after_keywords() {
        let out = redacted("Your key is 9f8A7b6C5d4E3f2A1b0C9d8E7f6A5b4C");
        assert_eq!(out, "Your key is [REDACTED]");
        let out = redacted("secret 3q2+7wAbCdEfGhIjKlMnOpQrStUvWx==");
        assert!(!out.contains("3q2+"));
        // long but not random
        kept("the key is aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        kept("key_name_for_the_configuration_option");
    }

    #[test]
    fn ordinary_output_is_untouched() {
        for text in [
            "Filesystem      Size  Used Avail Use% Mounted on\n/dev/sda1        50G   20G   28G  42% /",
            "root:x:0:0:root:/root:/bin/bash",
            "/etc/passwd:root:x:0:0:root:/root:/bin/bash",
            "PWD=/home/user",
            "[sudo] password for bob:",
            "Enter passphrase for key '/home/bob/.ssh/id_ed25519':",
            "nginx.service - A high performance web server",
            "commit 3f2a1b0c9d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a",
            "",
        ] {
            kept(text);
        }
    }
}
