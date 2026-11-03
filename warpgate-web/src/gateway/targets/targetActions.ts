import { ArrowUpRight, Monitor, Plug, Table2, Terminal } from '@lucide/svelte'
import { protocolHost, protocolPortString } from 'common/protocols'
import type { LucideIcon } from 'common/ui/kinds'
import {
    type Info,
    TargetClickAction,
    TargetKind,
    type TargetSnapshot,
} from 'gateway/lib/api'
import { openTargetsInNewTab } from 'gateway/lib/store'
import { get } from 'svelte/store'
import { push } from 'svelte-spa-router'

export type FilterId = 'all' | 'ssh' | 'http' | 'db' | 'k8s' | 'desktop'

export const FILTERS: { id: FilterId; label: string; kinds: TargetKind[] }[] = [
    { id: 'ssh', label: 'SSH', kinds: [TargetKind.Ssh] },
    { id: 'http', label: 'HTTP', kinds: [TargetKind.Http] },
    {
        id: 'db',
        label: 'Databases',
        kinds: [TargetKind.MySql, TargetKind.Postgres],
    },
    { id: 'k8s', label: 'Kubernetes', kinds: [TargetKind.Kubernetes] },
    {
        id: 'desktop',
        label: 'Desktops',
        kinds: [TargetKind.Rdp, TargetKind.Vnc],
    },
]

export function isDatabase(kind: TargetKind | undefined): boolean {
    return kind === TargetKind.MySql || kind === TargetKind.Postgres
}

export function isDesktop(kind: TargetKind | undefined): boolean {
    return kind === TargetKind.Rdp || kind === TargetKind.Vnc
}

/** Where a click on the target would take the browser, if anywhere */
export function urlForTarget(target: TargetSnapshot): string | undefined {
    if (target.kind === TargetKind.Http) {
        if (target.externalHost) {
            const port = location.port ? `:${location.port}` : ''
            return `${location.protocol}//${target.externalHost}${port}`
        }
        return `/?warpgate-target=${encodeURIComponent(target.name)}`
    }
    if (target.kind === TargetKind.Ssh) {
        return `/@warpgate#/web-ssh/start/${target.id}`
    }
    if (isDesktop(target.kind)) {
        return `/@warpgate#/web-desktop/start/${target.id}`
    }
    if (isDatabase(target.kind)) {
        return webDbUrl(target)
    }
}

export function webDbUrl(target: TargetSnapshot): string {
    return `/@warpgate#/web-db/start/${target.id}`
}

/** Mirrors `gateway/lib/webSessions` for the in-browser SQL console */
export function openWebDbSession(target: TargetSnapshot): void {
    const route = `/web-db/start/${target.id}`
    if (get(openTargetsInNewTab)) {
        window.open(`/@warpgate#${route}`, '_blank')
    } else if (location.pathname === '/@warpgate') {
        push(route)
    } else {
        location.href = `/@warpgate#${route}`
    }
}

/** A short "where is it" line for cards: the URL for web apps, else the endpoint */
export function targetAddress(
    target: TargetSnapshot,
    info: Info | undefined,
): string {
    const opts = { serverInfo: info, targetName: target.name }
    switch (target.kind) {
        case TargetKind.Http:
            return target.externalHost ?? `${location.host} · via Warpgate`
        case TargetKind.Ssh:
            return `${protocolHost(opts, 'ssh')}:${protocolPortString(opts, 'ssh')}`
        case TargetKind.MySql:
        case TargetKind.Postgres: {
            const protocol =
                target.kind === TargetKind.MySql ? 'mysql' : 'postgres'
            const endpoint = `${protocolHost(opts, protocol)}:${protocolPortString(opts, protocol)}`
            return target.defaultDatabaseName
                ? `${endpoint}/${target.defaultDatabaseName}`
                : endpoint
        }
        case TargetKind.Rdp:
            return `${protocolHost(opts, 'rdp')}:${protocolPortString(opts, 'rdp')}`
        case TargetKind.Vnc:
            return `${protocolHost(opts, 'vnc')}:${protocolPortString(opts, 'vnc')}`
        case TargetKind.Kubernetes:
            return `${protocolHost(opts, 'kubernetes')}:${protocolPortString(opts, 'kubernetes')}`
        default:
            return ''
    }
}

export type PrimaryAction =
    | { kind: 'web-ssh'; label: string; icon: LucideIcon; href: string }
    | { kind: 'web-desktop'; label: string; icon: LucideIcon; href: string }
    | { kind: 'web-db'; label: string; icon: LucideIcon; href: string }
    | { kind: 'http'; label: string; icon: LucideIcon; href: string }
    | { kind: 'sheet'; label: string; icon: LucideIcon; href?: undefined }

/** What the card's button does, given the server's web client settings */
export function primaryAction(
    target: TargetSnapshot,
    info: Info | undefined,
): PrimaryAction {
    const webClients = info?.webClientsEnabled ?? true
    const url = urlForTarget(target)
    if (target.kind === TargetKind.Http && url) {
        return { kind: 'http', label: 'Open', icon: ArrowUpRight, href: url }
    }
    if (target.kind === TargetKind.Ssh && webClients && url) {
        if (info?.targetClickAction === TargetClickAction.ShowInstructions) {
            return { kind: 'sheet', label: 'Connect', icon: Terminal }
        }
        return { kind: 'web-ssh', label: 'Terminal', icon: Terminal, href: url }
    }
    if (isDesktop(target.kind) && webClients && url) {
        return {
            kind: 'web-desktop',
            label: 'Desktop',
            icon: Monitor,
            href: url,
        }
    }
    if (isDatabase(target.kind) && webClients) {
        return {
            kind: 'web-db',
            label: 'Query',
            icon: Table2,
            href: webDbUrl(target),
        }
    }
    return { kind: 'sheet', label: 'Connect', icon: Plug }
}

export function greeting(date = new Date()): string {
    const hour = date.getHours()
    if (hour < 5 || hour >= 18) {
        return 'Good evening'
    }
    if (hour < 12) {
        return 'Good morning'
    }
    return 'Good afternoon'
}
