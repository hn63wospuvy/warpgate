import {
    api,
    type LogEntry,
    type Recording,
    RecordingKind,
    type Target,
    type TargetSessionSnapshot,
    type UserSessionSnapshot,
} from 'admin/lib/api'
import type { TargetKind } from 'gateway/lib/api'

export function initials(name: string | undefined): string {
    if (!name) {
        return '?'
    }
    const parts = name
        .split(/[\s._@-]+/)
        .filter(Boolean)
        .slice(0, 2)
    const letters = parts.map(p => p[0]).join('')
    return (letters || name.slice(0, 2)).toUpperCase()
}

export function targetKind(target: Target | undefined): TargetKind | null {
    return (target?.options.kind as TargetKind | undefined) ?? null
}

/** "4s", "12m 03s", "2h 05m", "3d 4h" */
export function formatSpan(ms: number): string {
    const total = Math.max(0, Math.floor(ms / 1000))
    const d = Math.floor(total / 86400)
    const h = Math.floor((total % 86400) / 3600)
    const m = Math.floor((total % 3600) / 60)
    const s = total % 60
    const pad = (n: number) => n.toString().padStart(2, '0')
    if (d) {
        return `${d}d ${h}h`
    }
    if (h) {
        return `${h}h ${pad(m)}m`
    }
    if (m) {
        return `${m}m ${pad(s)}s`
    }
    return `${s}s`
}

/** "m:ss" or "h:mm:ss" for player timestamps */
export function formatClock(seconds: number): string {
    const total = Math.max(0, Math.floor(seconds))
    const h = Math.floor(total / 3600)
    const m = Math.floor((total % 3600) / 60)
    const s = total % 60
    const pad = (n: number) => n.toString().padStart(2, '0')
    return h ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`
}

export function sessionDuration(
    session: { started: Date; ended?: Date },
    now: Date = new Date(),
): string {
    return formatSpan(
        (session.ended ?? now).getTime() - session.started.getTime(),
    )
}

/** Target sessions to show for a user session: the open ones while live, else all of them */
export function displayedTargetSessions(
    session: UserSessionSnapshot,
): TargetSessionSnapshot[] {
    const active = session.targetSessions.filter(t => !t.ended)
    return session.ended || !active.length ? session.targetSessions : active
}

/** Recordings that a player can tail live (raw traffic dumps can't be watched) */
export function isWatchable(recording: Recording): boolean {
    return (
        recording.kind === RecordingKind.Terminal ||
        recording.kind === RecordingKind.Desktop
    )
}

export function recordingLink(recording: Recording, userSessionId?: string) {
    return userSessionId
        ? `/status/recordings/${recording.id}?session=${userSessionId}`
        : `/status/recordings/${recording.id}`
}

/** Log values are stored as strings, sometimes still JSON-quoted */
export function logValue(entry: LogEntry, key: string): string | undefined {
    const raw = (entry.values as Record<string, unknown> | undefined)?.[key]
    if (raw === undefined || raw === null) {
        return undefined
    }
    return String(raw).replace(/^"|"$/g, '')
}

/**
 * Recordings carry only their target session's id. The audit event that opened
 * that target session is logged inside the user session's span, which recovers
 * the user session - used when a recording is opened without `?session=`.
 */
export async function findUserSessionForTargetSession(
    targetSessionId: string,
): Promise<string | undefined> {
    const entries = await api.getLogs({
        getLogsRequest: { target: 'audit', search: targetSessionId, limit: 20 },
    })
    return entries.find(
        e =>
            e.sessionId &&
            logValue(e, '_type') === 'TargetSessionStarted1' &&
            logValue(e, 'session_id') === targetSessionId,
    )?.sessionId
}

export interface DetectedCommand {
    id: string
    /** Seconds since the recording started */
    time: number
    command: string
}

/**
 * Shell commands detected by the SSH command audit (logged as "Shell command"
 * / "Exec command" in the user session), placed on the recording's timeline.
 */
export async function loadRecordingCommands(
    recording: Recording,
    userSessionId: string,
): Promise<DetectedCommand[]> {
    const start = recording.started.getTime()
    const end = recording.ended?.getTime() ?? Number.POSITIVE_INFINITY
    const result: DetectedCommand[] = []
    let before = recording.ended ? new Date(end + 1000) : undefined
    // Paged newest-first; stop once we're past the recording's start
    for (let page = 0; page < 10; page++) {
        const entries = await api.getLogs({
            getLogsRequest: {
                sessionId: userSessionId,
                search: 'command',
                after: new Date(start - 1000),
                before,
                limit: 500,
            },
        })
        for (const entry of entries) {
            const t = entry.timestamp.getTime()
            if (
                (entry.text === 'Shell command' ||
                    entry.text === 'Exec command') &&
                t >= start - 1000 &&
                t <= end + 1000
            ) {
                const command = logValue(entry, 'command')
                if (command && !result.some(c => c.id === entry.id)) {
                    result.push({
                        id: entry.id,
                        time: Math.max(0, (t - start) / 1000),
                        command,
                    })
                }
            }
        }
        if (entries.length < 500) {
            break
        }
        before = new Date(Math.min(...entries.map(e => e.timestamp.getTime())))
    }
    return result.sort((a, b) => a.time - b.time)
}
