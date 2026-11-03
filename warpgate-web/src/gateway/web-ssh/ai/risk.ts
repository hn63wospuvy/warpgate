// Client-side copy of a minimal destructive-command check. The server already
// classifies every command; this can only ever raise the risk it reports,
// never lower it. Pure module (no runtime imports) so it can be tested with
// plain Node.

export type Risk = 'safe' | 'caution' | 'destructive'

const RANK: Record<Risk, number> = { safe: 0, caution: 1, destructive: 2 }

const DESTRUCTIVE: RegExp[] = [
    // rm with recursive/force flags, or anything aimed at /
    /\brm\s+(?:[^|;&]*\s)?(?:-[a-zA-Z]*[rRf]|--recursive|--force)/,
    /\brm\s+(?:[^|;&]*\s)?\/(?:\*|\s|$)/,
    /\bmkfs(?:\.\w+)?\b/,
    /\bdd\b[^|;&]*\bof=/,
    /\b(?:shred|wipefs|fdisk|sfdisk|parted|sgdisk)\b/,
    /:\(\)\s*\{/,
    /\b(?:shutdown|reboot|poweroff|halt)\b/,
    /\b(?:init|telinit)\s+[06]\b/,
    />\s*\/dev\/(?:sd|nvme|vd|xvd|hd|mmcblk)/,
    /\b(?:chmod|chown|chgrp)\s+(?:[^|;&]*\s)?-[a-z]*R[a-z]*\s+(?:[^|;&]*\s)?\/(?:\s|$)/,
    /\btruncate\s+-s/,
    /\bfind\b[^|;&]*\s-delete\b/,
    /\bgit\s+push\b[^|;&]*(?:\s--force(?:-with-lease)?\b|\s-f\b|\s\+\S)/,
    /\bgit\s+reset\s+[^|;&]*--hard\b/,
    /\bgit\s+clean\s+[^|;&]*-[a-z]*f/,
    /\bdocker\s+(?:rm|rmi|kill)\b/,
    /\bdocker\s+(?:container|image|volume|network|system|builder)\s+(?:rm|prune)\b/,
    /\bkubectl\s+(?:[^|;&]*\s)?delete\b/,
    /\bhelm\s+(?:uninstall|delete)\b/,
    /\b(?:drop|truncate)\s+(?:table|database|schema|index|user)\b/i,
    /\bdelete\s+from\b/i,
    /\biptables\s+(?:[^|;&]*\s)?-(?:F|X)\b/,
    /\b(?:userdel|groupdel|deluser)\b/,
    /\bcrontab\s+(?:[^|;&]*\s)?-r\b/,
    /\b(?:apt|apt-get|yum|dnf|zypper)\s+(?:[^|;&]*\s)?(?:remove|purge|autoremove|erase)\b/,
    /\bpacman\s+-R/,
    /\bsystemctl\s+(?:stop|disable|mask|kill)\s+[^|;&]*\b(?:sshd?|network|networking|NetworkManager|systemd-networkd)\b/,
    /\bmv\s+[^|;&]*\s\/(?:bin|boot|etc|lib|lib64|sbin|usr)(?:\/\S*)?\s*$/,
]

const CAUTION: RegExp[] = [
    /\bkill\s+-(?:9|KILL|s\s+KILL)\b/,
    /\b(?:killall|pkill)\b/,
    /\bsystemctl\s+(?:stop|disable|mask|restart|kill)\b/,
    /\bservice\s+\S+\s+(?:stop|restart)\b/,
    /\brm\b/,
    /\bmv\b/,
    /\bsudo\b/,
    /\b(?:apt|apt-get|yum|dnf|zypper)\s+(?:[^|;&]*\s)?(?:install|upgrade|update)\b/,
    /(?:^|[^>2&])>\s*(?!\/dev\/null)[^\s&>]/,
    // things that change state, so they can never count as "safe"
    /(?:^|[|;&(]|\bsudo|\bxargs|\benv|\btimeout)\s*(?:\S*\/)?(?:cp|mkdir|rmdir|touch|ln|chmod|chown|chgrp|install|truncate|tee|dd|passwd|useradd|usermod|groupadd|mount|umount|crontab|iptables|nft|ufw|kill|wget)(?:\s|$)/,
    /\b(?:sed|perl)\s+(?:[^|;&]*\s)?-[a-zA-Z]*i/,
    /\bgit\s+(?:checkout|commit|pull|push|merge|rebase|stash|apply|am|cherry-pick|restore|switch|reset|clean|tag|branch\s+-[dDmM])\b/,
    /\bsystemctl\s+(?:start|enable|reload|daemon-reload|set-property|edit|isolate)\b/,
    /\bservice\s+\S+\s+(?:start|reload)\b/,
    /\bdocker\s+(?:run|exec|start|stop|restart|pull|build|create|cp|commit|tag|push|compose\s+(?:up|down|restart|pull|build))\b/,
    /\bkubectl\s+(?:apply|create|edit|patch|replace|scale|rollout|exec|cp|set|label|annotate|drain|cordon|uncordon|taint)\b/,
    /\bip\s+(?:link|addr|address|route|rule|neigh)\s+(?:add|del|delete|set|change|replace|flush)\b/,
    /\b(?:npm|pnpm|yarn|pip3?|gem|cargo|go)\s+(?:install|uninstall|remove|add|update|upgrade)\b/,
    /\bmake\s+(?:install|clean)\b/,
    /\bcurl\b[^|;&]*\s(?:-[a-zA-Z]*[oO]\b|--output|--remote-name|-T\b|--upload-file|-X\s*(?:POST|PUT|PATCH|DELETE)|--data|-d\b|-F\b)/,
]

/** The client's own (conservative) opinion of a command's risk */
export function localRisk(command: string): Risk {
    if (DESTRUCTIVE.some(re => re.test(command))) {
        return 'destructive'
    }
    if (CAUTION.some(re => re.test(command))) {
        return 'caution'
    }
    // whatever can't be read off the text can't be called safe
    if (transparencyIssue(command)) {
        return 'caution'
    }
    return 'safe'
}

/** max(server risk, client risk): the client can only escalate */
export function escalateRisk(serverRisk: string, command: string): Risk {
    const server: Risk =
        serverRisk === 'safe' ||
        serverRisk === 'caution' ||
        serverRisk === 'destructive'
            ? serverRisk
            : 'caution'
    const local = localRisk(command)
    return RANK[local] > RANK[server] ? local : server
}

/** Commands that are known to take over the terminal UI */
const INTERACTIVE =
    /^\s*(?:sudo\s+)?(?:vi|vim|nvim|nano|emacs|less|more|top|htop|btop|watch|tmux|screen|mc|ncdu|man|ssh|mysql|psql|redis-cli|python3?|node|irb)\s*$|^\s*(?:sudo\s+)?(?:vi|vim|nvim|nano|emacs|less|more|top|htop|man|tmux|screen|watch)\s/

/** The server's flag, OR'ed with a client-side check (escalation only) */
export function escalateInteractive(
    serverInteractive: boolean,
    command: string,
): boolean {
    return serverInteractive || INTERACTIVE.test(command)
}

// --- Auto mode gate ---------------------------------------------------------
// The model's risk label and the denylist above can be fooled (and terminal
// output fed back to the model can carry prompt injection), so Auto mode only
// runs commands whose whole effect can be read off their text.

/** Invisible or control characters that could hide what a command does */
const HIDDEN_CHARS =
    // biome-ignore lint/suspicious/noControlCharactersInRegex: matching control characters is the point
    /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb]/

/**
 * Commands with control/invisible characters can't be displayed faithfully,
 * so they are never sent to the shell (newlines and tabs are visible).
 */
export function hasHiddenCharacters(command: string): boolean {
    return HIDDEN_CHARS.test(command)
}

/** Shows control/invisible characters as \xNN / \u{NNNN} escapes */
export function revealHidden(command: string): string {
    return command.replace(new RegExp(HIDDEN_CHARS.source, 'g'), c => {
        const code = c.codePointAt(0) ?? 0
        return code < 0x100
            ? `\\x${code.toString(16).padStart(2, '0')}`
            : `\\u{${code.toString(16)}}`
    })
}

const SHELLS = '(?:ba|z|da|k|a|tc|c|fi|mk|y)?sh'
const INTERPRETERS =
    'python[\\d.]*|pypy[\\d.]*|perl|ruby|node|nodejs|deno|bun|php[\\d.]*|lua[\\d.]*|tclsh|wish|Rscript|osascript|pwsh|powershell|jshell|groovy|scala|java|irb|gdb|expect'
/**
 * `alts` in command position. Chaining (`;`, `&&`, `||`, newlines) is
 * rejected first, so a command starts at the beginning, after a pipe, or
 * inside a subshell paren; an optional directory prefix (/usr/bin/…) is
 * allowed. `rest` must follow (default: end of word).
 */
const atCommand = (alts: string, rest = '(?=\\s|$)') =>
    new RegExp(`(?:^|[|(])\\s*(?:\\S*/)?(?:${alts})${rest}`)

/** Redirections that don't write files; removed before looking for `>` */
const ALLOWED_REDIRECTS =
    /\d?>&\d|&?\d?>{1,2}\s*\/dev\/null(?=\s|$)|\d?<\s*\/dev\/null(?=\s|$)/g

const TRANSPARENCY_RULES: [RegExp, string][] = [
    [/[\r\n]/, 'has several lines'],
    [HIDDEN_CHARS, 'contains hidden control characters'],
    [/\$\(|`|[<>]\(/, 'uses command substitution'],
    [/;|&&|\|\|/, 'runs several commands'],
    [/<</, 'uses a here-document'],
    [
        atCommand('sudo|su|doas|pkexec|runuser|sg|newgrp|chroot|nsenter'),
        'runs as another user',
    ],
    [atCommand('eval|exec|source|\\.|builtin'), 'runs code indirectly'],
    [atCommand('command', '\\s+(?!-[vV]\\b)'), 'runs code indirectly'],
    [
        new RegExp(
            `\\|\\s*(?:\\S*/)?(?:${SHELLS}|${INTERPRETERS}|source|\\.)(?=\\s|$)`,
        ),
        'pipes into a shell or interpreter',
    ],
    [
        atCommand(
            `${SHELLS}|${INTERPRETERS}`,
            '(?:\\s+\\S+)*?\\s+(?:-[a-zA-Z]*[ceErpx]\\b|--eval|--command|--print|--exec)',
        ),
        'runs a script one-liner',
    ],
    [
        /\b[gnm]?awk\b.*(?:\bsystem\s*\(|\|\s*["'$]|\bprint[^'"]*>|getline|\bclose\s*\()/,
        'runs a script one-liner',
    ],
    // any other use of a shell/interpreter runs a script file
    [
        atCommand(
            `${SHELLS}|${INTERPRETERS}`,
            '\\s+(?!-{1,2}[vV](?:ersion)?(?:\\s|$))\\S',
        ),
        'runs a script',
    ],
    [
        atCommand('\\.{1,2}/\\S*|\\S+\\.(?:sh|bash|py|pl|rb|js|php|lua)'),
        'runs a script',
    ],
    [/\bxargs\b/, 'runs commands through xargs'],
    [
        /\bfind\b.*\s-(?:exec|execdir|ok|okdir|delete|fprint\w*|fls)\b/,
        'runs commands on find results',
    ],
    [
        /\bbase64\b.*\s(?:-d|-D|--decode)\b|\bxxd\b.*\s-r|\buudecode\b|\bopenssl\b.*\s-d\b|\bprintf\b.*\\x[0-9a-f]|\becho\s+-e\b.*\\x[0-9a-f]/i,
        'decodes hidden content',
    ],
    [
        atCommand('nohup|setsid|disown|daemonize|at|batch'),
        'runs in the background',
    ],
    [/(?:^|[^&>|<])&(?![&>])/, 'runs in the background'],
    [
        atCommand(
            'env|nice|ionice|timeout|time|stdbuf|watch|strace|ltrace|unbuffer|script|flock|chrt|taskset|systemd-run|busybox|ssh',
            '\\s+[^|\\s]',
        ),
        'runs another command',
    ],
    [/(?:^|[\s|])tee(?:\s|$)/, 'writes to a file'],
]

/**
 * Why a command is not "transparent" enough to run without approval, or
 * null. Transparent = one plain command (optionally piped through filters)
 * whose effect can be read off its text: no substitution, no indirection, no
 * interpreters, no decoding, no writes to files, no privilege changes, no
 * background jobs, no chaining.
 */
export function transparencyIssue(command: string): string | null {
    if (!command.trim()) {
        return 'is empty'
    }
    for (const [re, reason] of TRANSPARENCY_RULES) {
        if (re.test(command)) {
            return reason
        }
    }
    if (/>/.test(command.replace(ALLOWED_REDIRECTS, ''))) {
        return 'writes to a file'
    }
    return null
}

/**
 * Why a proposed command needs approval in Auto mode, or null when it may
 * run automatically: only safe, non-interactive, transparent commands.
 */
export function autoRunBlocker(
    command: string,
    risk: Risk,
    interactive: boolean,
): string | null {
    const issue = transparencyIssue(command)
    if (issue) {
        return issue
    }
    if (risk !== 'safe') {
        return `rated ${risk}`
    }
    if (interactive) {
        return 'interactive'
    }
    return null
}

// Programs that take over the whole screen or never return to the prompt by
// themselves. Their output can't be captured; they are handed to the terminal.
const FULL_SCREEN_PROGRAMS = new Set([
    'vi',
    'vim',
    'nvim',
    'view',
    'nano',
    'pico',
    'emacs',
    'micro',
    'joe',
    'ed',
    'top',
    'htop',
    'btop',
    'atop',
    'iotop',
    'iftop',
    'nload',
    'glances',
    'nmon',
    'less',
    'more',
    'most',
    'man',
    'info',
    'watch',
    'tmux',
    'screen',
    'byobu',
    'mc',
    'ranger',
    'nnn',
    'vifm',
    'tig',
    'lazygit',
    'k9s',
    'ncdu',
    'mutt',
    'mysql',
    'psql',
    'sqlite3',
    'redis-cli',
    'mongo',
    'mongosh',
    'python',
    'python3',
    'node',
    'irb',
    'ipython',
    'ssh',
    'telnet',
    'ftp',
    'sftp',
    'bash',
    'sh',
    'zsh',
    'fish',
    'su',
])

/**
 * Does the command open a full-screen or never-ending program (vim, top,
 * less, `tail -f`, a bare REPL)? Line prompts (sudo, read, apt's [Y/n]) are
 * not: those are answered in the panel.
 */
export function isFullScreenCommand(command: string): boolean {
    const words = command.trim().split(/\s+/)
    let i = 0
    // skip leading VAR=value assignments and sudo/env wrappers
    while (
        i < words.length &&
        (/^[A-Za-z_][A-Za-z0-9_]*=/.test(words[i] ?? '') ||
            ['sudo', 'env', 'command', 'exec', 'nice'].includes(words[i] ?? ''))
    ) {
        i++
        while (i < words.length && (words[i] ?? '').startsWith('-')) {
            i++
        }
    }
    const program = (words[i] ?? '').split('/').pop() ?? ''
    const args = words.slice(i + 1)
    const follows = args.some(
        a => /^--(follow|watch)$/.test(a) || /^-[a-zA-Z]*f[a-zA-Z]*$/.test(a),
    )
    if ((program === 'tail' || program === 'journalctl') && follows) {
        return true
    }
    // `kubectl logs -f`, `docker logs -f` (not `kubectl apply -f file`)
    if (
        (program === 'kubectl' || program === 'docker') &&
        args.includes('logs') &&
        follows
    ) {
        return true
    }
    if (!FULL_SCREEN_PROGRAMS.has(program)) {
        return false
    }
    // REPLs and clients only take over when started without a command/script
    if (
        [
            'mysql',
            'psql',
            'sqlite3',
            'redis-cli',
            'mongo',
            'mongosh',
            'python',
            'python3',
            'node',
            'bash',
            'sh',
            'zsh',
            'fish',
            'su',
            'ssh',
        ].includes(program)
    ) {
        return (
            !args.some(a => /^(-c|-e|--execute|--eval|--command)$/.test(a)) &&
            !(
                program === 'ssh' &&
                args.filter(a => !a.startsWith('-')).length > 1
            ) &&
            !(
                [
                    'python',
                    'python3',
                    'node',
                    'bash',
                    'sh',
                    'zsh',
                    'fish',
                ].includes(program) && args.some(a => !a.startsWith('-'))
            )
        )
    }
    return true
}
