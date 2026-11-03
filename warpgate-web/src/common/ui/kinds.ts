import {
    Container,
    Database,
    Globe,
    Monitor,
    MonitorSmartphone,
    Terminal,
} from '@lucide/svelte'
import { TARGET_KIND_LABELS } from 'common/targetKinds'
import { TargetKind } from 'gateway/lib/api'

export type LucideIcon = typeof Terminal

interface KindStyle {
    icon: LucideIcon
    /** OKLCH hue used for the kind's badge and icon tile */
    hue: number
}

const KIND_STYLES: Record<TargetKind, KindStyle> = {
    [TargetKind.Ssh]: { icon: Terminal, hue: 170 },
    [TargetKind.Http]: { icon: Globe, hue: 250 },
    [TargetKind.MySql]: { icon: Database, hue: 60 },
    [TargetKind.Postgres]: { icon: Database, hue: 295 },
    [TargetKind.Kubernetes]: { icon: Container, hue: 210 },
    [TargetKind.Vnc]: { icon: Monitor, hue: 30 },
    [TargetKind.Rdp]: { icon: MonitorSmartphone, hue: 330 },
}

export function kindIcon(kind: TargetKind): LucideIcon {
    return KIND_STYLES[kind]?.icon ?? Terminal
}

export function kindHue(kind: TargetKind): number {
    return KIND_STYLES[kind]?.hue ?? 170
}

/** Short label for badges; Postgres is abbreviated like in the design */
export function kindLabel(kind: TargetKind): string {
    if (kind === TargetKind.Postgres) {
        return 'Postgres'
    }
    return TARGET_KIND_LABELS[kind] ?? kind
}

/** Inline style giving an element the kind's tinted foreground/background */
export function kindTint(kind: TargetKind): string {
    const hue = kindHue(kind)
    return `color: oklch(var(--wg-kind-fg-l) 0.12 ${hue}); background: oklch(var(--wg-kind-bg-l) var(--wg-kind-bg-c) ${hue});`
}

export function isDatabaseKind(kind: TargetKind): boolean {
    return kind === TargetKind.MySql || kind === TargetKind.Postgres
}
