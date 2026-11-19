import {
    Database,
    FileArchive,
    FileCode,
    FileMusic,
    FileSpreadsheet,
    FileSymlink,
    FileText,
    FileType,
    FileVideoCamera,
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

export type PreviewKind =
    | 'image'
    | 'sqlite'
    | 'pdf'
    | 'docx'
    | 'sheet'
    | 'video'
    | 'audio'
    | 'text'

const IMAGE_RE = /\.(png|jpe?g|gif|webp|svg|bmp|ico|avif)$/i
const SQLITE_RE = /\.(db|sqlite3?)$/i
const PDF_RE = /\.pdf$/i
// legacy binary .doc isn't supported by the renderer
const DOCX_RE = /\.(docx|docm|dotx)$/i
const SHEET_RE = /\.(xlsx|xlsm|xlsb|xls|ods)$/i
const VIDEO_RE = /\.(mp4|m4v|webm|mov|ogv)$/i
const AUDIO_RE = /\.(mp3|wav|ogg|oga|m4a|flac|aac|opus)$/i
const ARCHIVE_RE = /\.(tar|gz|tgz|zip|bz2|xz|zst|7z|rar)$/i
const CODE_RE =
    /\.(py|js|mjs|ts|tsx|jsx|rs|go|rb|php|java|c|h|cpp|sh|bash|zsh|yml|yaml|toml|ini|conf|cfg|json|xml|html|css|scss|sql)$/i

const MB = 1024 * 1024

/**
 * Largest file each kind of preview loads. Media streams from the server (with
 * range requests for seeking), so it has no limit.
 */
export const PREVIEW_LIMITS: Record<PreviewKind, number> = {
    text: 1 * MB,
    image: 10 * MB,
    sqlite: 50 * MB,
    pdf: 50 * MB,
    docx: 30 * MB,
    sheet: 30 * MB,
    video: Number.POSITIVE_INFINITY,
    audio: Number.POSITIVE_INFINITY,
}

/** Plural noun for a preview kind, as in "the limit for ___" */
export const PREVIEW_KIND_LABELS: Record<PreviewKind, string> = {
    text: 'text files',
    image: 'images',
    sqlite: 'databases',
    pdf: 'PDFs',
    docx: 'Word documents',
    sheet: 'spreadsheets',
    video: 'videos',
    audio: 'audio files',
}

const KIND_PATTERNS: [PreviewKind, RegExp][] = [
    ['image', IMAGE_RE],
    ['sqlite', SQLITE_RE],
    ['pdf', PDF_RE],
    ['docx', DOCX_RE],
    ['sheet', SHEET_RE],
    ['video', VIDEO_RE],
    ['audio', AUDIO_RE],
]

export function previewKind(name: string): PreviewKind {
    return KIND_PATTERNS.find(([, re]) => re.test(name))?.[0] ?? 'text'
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
    if (PDF_RE.test(n)) {
        return FileType
    }
    if (SHEET_RE.test(n) || /\.(csv|tsv)$/i.test(n)) {
        return FileSpreadsheet
    }
    if (VIDEO_RE.test(n)) {
        return FileVideoCamera
    }
    if (AUDIO_RE.test(n)) {
        return FileMusic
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

/** Largest OSC 52 payload accepted (base64 characters) */
const OSC52_MAX = 4 * 1024 * 1024

/**
 * The text of an OSC 52 clipboard write (`ESC ] 52 ; <selection> ; <base64> BEL`, data is
 * what follows `52;`), as sent by programs that copy over SSH (Claude Code, vim, tmux).
 * Clipboard queries (`?`) and clears get null: the remote never reads the clipboard.
 */
export function parseOsc52(data: string): string | null {
    const sep = data.indexOf(';')
    if (sep < 0 || !/^[cpqs0-7]*$/.test(data.slice(0, sep))) {
        return null
    }
    const payload = data.slice(sep + 1).replace(/\s+/g, '')
    if (!payload || payload === '?' || payload.length > OSC52_MAX) {
        return null
    }
    try {
        const bytes = Uint8Array.from(atob(payload), c => c.charCodeAt(0))
        return new TextDecoder().decode(bytes)
    } catch {
        return null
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
