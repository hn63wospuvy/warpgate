// Workspace sessions: named, resumable (and shareable) sessions on a target.
// A web SSH session's shells and a DB console's tabs live in one; opening a
// target either resumes one of its sessions or starts a new one.

import { get } from 'svelte/store'
import { push } from 'svelte-spa-router'
import {
    api,
    TargetKind,
    type TargetSnapshot,
    type WorkspaceSessionInfo,
    WorkspaceSessionKind,
} from './api'
import { openTargetsInNewTab } from './store'

export function sessionRoute(
    id: string,
    query?: Record<string, string>,
): string {
    const qs = query ? `?${new URLSearchParams(query)}` : ''
    return `/session/${id}${qs}`
}

export function openRoute(route: string): void {
    if (get(openTargetsInNewTab)) {
        window.open(`/@warpgate#${route}`, '_blank')
    } else if (location.pathname === '/@warpgate') {
        push(route)
    } else {
        location.href = `/@warpgate#${route}`
    }
}

export function openSession(session: WorkspaceSessionInfo): void {
    openRoute(sessionRoute(session.id))
}

export function supportsSessions(kind: TargetKind | undefined): boolean {
    return (
        kind === TargetKind.Ssh ||
        kind === TargetKind.MySql ||
        kind === TargetKind.Postgres
    )
}

/** Remembers whether new web SSH sessions keep running in the background */
const PERSISTENT_KEY = 'warpgateNewSessionPersistent'

export function defaultPersistent(): boolean {
    try {
        return localStorage.getItem(PERSISTENT_KEY) !== '0'
    } catch {
        return true
    }
}

export function rememberPersistent(persistent: boolean): void {
    try {
        localStorage.setItem(PERSISTENT_KEY, persistent ? '1' : '0')
    } catch {
        // private mode
    }
}

export async function createSession(
    target: Pick<TargetSnapshot, 'id'>,
    options: { name?: string; persistent?: boolean } = {},
): Promise<WorkspaceSessionInfo> {
    return api.createWorkspaceSession({
        createWorkspaceSessionBody: {
            targetId: target.id,
            name: options.name,
            persistent: options.persistent ?? defaultPersistent(),
        },
    })
}

export function listSessions(
    targetId?: string,
): Promise<WorkspaceSessionInfo[]> {
    return api.getWorkspaceSessions({ targetId })
}

export function kindLabel(kind: WorkspaceSessionKind): string {
    return kind === WorkspaceSessionKind.Ssh ? 'Terminal' : 'Query console'
}

export function relativeTime(date: Date, now = Date.now()): string {
    const seconds = Math.max(0, (now - date.getTime()) / 1000)
    if (seconds < 60) {
        return 'just now'
    }
    const minutes = Math.floor(seconds / 60)
    if (minutes < 60) {
        return `${minutes} min ago`
    }
    const hours = Math.floor(minutes / 60)
    if (hours < 24) {
        return `${hours} h ago`
    }
    const days = Math.floor(hours / 24)
    return days === 1 ? 'yesterday' : `${days} days ago`
}
