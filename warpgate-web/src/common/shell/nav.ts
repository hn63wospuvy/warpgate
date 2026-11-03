import {
    Activity,
    BookKey,
    Film,
    Inbox,
    KeyRound,
    Network,
    Ruler,
    ScrollText,
    Server,
    Settings2,
    ShieldAlert,
    SlidersHorizontal,
    Sparkles,
    Ticket,
    UserRound,
    Users,
    Vault,
} from '@lucide/svelte'
import type { LucideIcon } from 'common/ui/kinds'
import type { Info } from 'gateway/lib/api'

export type ShellApp = 'gateway' | 'admin'
export type NavSection = 'access' | 'admin' | 'settings'

export interface NavItem {
    id: string
    label: string
    icon: LucideIcon
    section: NavSection
    app: ShellApp
    /** Hash route inside the item's app */
    route: string
    /** Extra hash route prefixes that mark this item active */
    match?: RegExp
}

const APP_BASE: Record<ShellApp, string> = {
    gateway: '/@warpgate',
    admin: '/@warpgate/admin',
}

export function navHref(item: Pick<NavItem, 'app' | 'route'>): string {
    return `${APP_BASE[item.app]}#${item.route}`
}

export const SECTION_LABELS: Record<NavSection, string> = {
    access: 'Access',
    admin: 'Administration',
    settings: 'Settings',
}

export function buildNav(info: Info | undefined): NavItem[] {
    const items: NavItem[] = [
        {
            id: 'targets',
            label: 'Targets',
            icon: Server,
            section: 'access',
            app: 'gateway',
            route: '/',
            match: /^\/(web-ssh|web-db|web-desktop)\b/,
        },
    ]
    if (info?.ticketSelfServiceEnabled) {
        items.push({
            id: 'ticketRequests',
            label: 'Access requests',
            icon: Inbox,
            section: 'access',
            app: 'gateway',
            route: '/ticket-requests',
        })
    }
    items.push({
        id: 'profile',
        label: 'Profile & security',
        icon: UserRound,
        section: 'access',
        app: 'gateway',
        route: '/profile',
        match: /^\/profile/,
    })

    const p = info?.adminPermissions
    if (!p) {
        return items
    }
    const admin = (
        item: Omit<NavItem, 'app' | 'section'>,
        section: NavSection = 'admin',
    ) => items.push({ ...item, app: 'admin', section })

    if (p.sessionsView) {
        admin({
            id: 'sessions',
            label: 'Live sessions',
            icon: Activity,
            route: '/status/sessions',
            match: /^\/status\/sessions\/./,
        })
    }
    if (p.recordingsView) {
        admin({
            id: 'recordings',
            label: 'Recordings',
            icon: Film,
            route: '/recordings',
            match: /^\/(recordings|status\/recordings)/,
        })
    }
    if (
        p.usersEdit ||
        p.usersCreate ||
        p.accessRolesEdit ||
        p.adminRolesManage
    ) {
        admin({
            id: 'users',
            label: 'Users & roles',
            icon: Users,
            route: '/config/users',
            match: /^\/config\/(users|access-roles|admin-roles)/,
        })
    }
    if (p.targetsEdit || p.targetsCreate) {
        admin({
            id: 'targetsAdmin',
            label: 'Target config',
            icon: Settings2,
            route: '/config/targets',
            match: /^\/config\/(targets|target-groups)/,
        })
    }
    if (p.ticketsCreate || p.ticketsDelete || p.ticketRequestsManage) {
        admin({
            id: 'tickets',
            label: 'Tickets',
            icon: Ticket,
            route: '/config/tickets',
            match: /^\/config\/tickets/,
        })
    }
    admin({
        id: 'logs',
        label: 'Logs',
        icon: ScrollText,
        route: '/log',
        match: /^\/log/,
    })

    if (p.approveSessions || p.ticketRequestsManage) {
        admin(
            {
                id: 'requests',
                label: 'Approval requests',
                icon: Inbox,
                route: '/status/requests',
            },
            'settings',
        )
    }
    if (p.configEdit) {
        admin(
            {
                id: 'sshKeys',
                label: 'SSH keys',
                icon: KeyRound,
                route: '/config/ssh',
            },
            'settings',
        )
        admin(
            {
                id: 'policies',
                label: 'Policies',
                icon: Ruler,
                route: '/config/policies',
            },
            'settings',
        )
        admin(
            {
                id: 'ldap',
                label: 'LDAP servers',
                icon: BookKey,
                route: '/config/ldap-servers',
                match: /^\/config\/ldap-servers/,
            },
            'settings',
        )
        admin(
            {
                id: 'secretBackends',
                label: 'Secret backends',
                icon: Vault,
                route: '/config/secret-backends',
            },
            'settings',
        )
        admin(
            {
                id: 'aiAssistant',
                label: 'AI assistant',
                icon: Sparkles,
                route: '/config/ai',
            },
            'settings',
        )
        admin(
            {
                id: 'loginProtection',
                label: 'Login protection',
                icon: ShieldAlert,
                route: '/status/login-protection',
            },
            'settings',
        )
        admin(
            {
                id: 'network',
                label: 'Network',
                icon: Network,
                route: '/status/network',
            },
            'settings',
        )
        admin(
            {
                id: 'parameters',
                label: 'Global parameters',
                icon: SlidersHorizontal,
                route: '/config/parameters',
            },
            'settings',
        )
    }
    return items
}

export function findActive(
    items: NavItem[],
    app: ShellApp,
    route: string,
): NavItem | undefined {
    const candidates = items.filter(i => i.app === app)
    return (
        candidates.find(i => i.route === route) ??
        candidates.find(i => i.match?.test(route)) ??
        candidates.find(i => i.route !== '/' && route.startsWith(i.route))
    )
}
