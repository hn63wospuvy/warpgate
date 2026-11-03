import {
    Database,
    FileArchive,
    FileCode,
    FileSymlink,
    FileText,
    Folder,
    Image,
    ScrollText,
} from '@lucide/svelte'
import type { SftpEntry } from 'gateway/lib/sftp'

export function formatSize(bytes: number | null | undefined): string {
    if (bytes === null || bytes === undefined) {
        return '—'
    }
    const units = ['B', 'KB', 'MB', 'GB', 'TB']
    let value = bytes
    let i = 0
    while (value >= 1024 && i < units.length - 1) {
        value /= 1024
        i++
    }
    return `${i === 0 ? value : value.toFixed(value < 10 ? 1 : 0)} ${units[i]}`
}

export function formatModified(iso: string | null): string {
    if (!iso) {
        return ''
    }
    const date = new Date(iso)
    if (Number.isNaN(date.getTime())) {
        return ''
    }
    const diff = (Date.now() - date.getTime()) / 1000
    if (diff >= 0 && diff < 60) {
        return 'Just now'
    }
    if (diff >= 0 && diff < 3600) {
        return `${Math.floor(diff / 60)} min ago`
    }
    if (diff >= 0 && diff < 86400) {
        return `${Math.floor(diff / 3600)} h ago`
    }
    const sameYear = date.getFullYear() === new Date().getFullYear()
    return date.toLocaleDateString(undefined, {
        day: 'numeric',
        month: 'short',
        year: sameYear ? undefined : 'numeric',
    })
}

export function formatDuration(totalSeconds: number): string {
    const s = Math.max(0, Math.floor(totalSeconds))
    const pad = (n: number) => String(n).padStart(2, '0')
    return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`
}

export type PreviewKind = 'image' | 'sqlite' | 'text'

const IMAGE_RE = /\.(png|jpe?g|gif|webp|svg|bmp|ico|avif)$/i
const SQLITE_RE = /\.(db|sqlite3?)$/i
const ARCHIVE_RE = /\.(tar|gz|tgz|zip|bz2|xz|zst|7z|rar)$/i
const CODE_RE =
    /\.(py|js|mjs|ts|tsx|jsx|rs|go|rb|php|java|c|h|cpp|sh|bash|zsh|yml|yaml|toml|ini|conf|cfg|json|xml|html|css|scss|sql)$/i

export const PREVIEW_LIMITS: Record<PreviewKind, number> = {
    text: 1024 * 1024,
    image: 10 * 1024 * 1024,
    sqlite: 50 * 1024 * 1024,
}

export function previewKind(name: string): PreviewKind {
    if (IMAGE_RE.test(name)) {
        return 'image'
    }
    if (SQLITE_RE.test(name)) {
        return 'sqlite'
    }
    return 'text'
}

export function entryIcon(entry: SftpEntry): typeof FileText {
    if (entry.kind === 'dir') {
        return Folder
    }
    if (entry.kind === 'symlink') {
        return FileSymlink
    }
    const n = entry.name
    if (IMAGE_RE.test(n)) {
        return Image
    }
    if (SQLITE_RE.test(n)) {
        return Database
    }
    if (ARCHIVE_RE.test(n)) {
        return FileArchive
    }
    if (/\.log(\.\d+)?$/i.test(n)) {
        return ScrollText
    }
    if (CODE_RE.test(n)) {
        return FileCode
    }
    return FileText
}

/** Parses the payload of an OSC 7 sequence (`file://host/path`) into a path */
export function parseOsc7(data: string): string | null {
    const raw = /^file:\/\/[^/]*(\/.*)$/.exec(data.trim())?.[1]
    if (!raw) {
        return null
    }
    try {
        return decodeURIComponent(raw)
    } catch {
        return raw
    }
}

/** Replaces the home directory prefix with `~` */
export function shortPath(path: string, home: string | null): string {
    if (!home || home === '/') {
        return path
    }
    if (path === home) {
        return '~'
    }
    if (path.startsWith(`${home}/`)) {
        return `~${path.slice(home.length)}`
    }
    return path
}
