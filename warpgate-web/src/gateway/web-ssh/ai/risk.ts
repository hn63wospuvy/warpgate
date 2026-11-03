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
]

/** The client's own (conservative) opinion of a command's risk */
export function localRisk(command: string): Risk {
    if (DESTRUCTIVE.some(re => re.test(command))) {
        return 'destructive'
    }
    if (CAUTION.some(re => re.test(command))) {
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
