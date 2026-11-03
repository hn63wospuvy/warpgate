<script lang="ts">
    import { ChevronRight, LogOut, Menu, Search, X } from '@lucide/svelte'
    import { logoUrl } from 'common/helpers'
    import RequestsButton from 'common/RequestsButton.svelte'
    import Toaster from 'common/ui/Toaster.svelte'
    import { serverInfo } from 'gateway/lib/store'
    import type { Snippet } from 'svelte'
    import CommandPalette from './CommandPalette.svelte'
    import {
        buildNav,
        findActive,
        type NavItem,
        type NavSection,
        navHref,
        SECTION_LABELS,
        type ShellApp,
    } from './nav'
    import { initials, logout, singleLogout } from './session'
    import ThemeToggle from './ThemeToggle.svelte'

    interface Props {
        app: ShellApp
        /** Current hash route, e.g. `/config/users` */
        route: string
        /** Overrides the breadcrumb's page title */
        pageTitle?: string
        /** Lets wide pages (logs) use the full content width */
        wide?: boolean
        /** Live session count shown next to "Live sessions" */
        sessionBadge?: number
        children: Snippet
    }

    const {
        app,
        route,
        pageTitle,
        wide = false,
        sessionBadge,
        children,
    }: Props = $props()

    let navOpen = $state(false)
    let paletteOpen = $state(false)
    let isMobile = $state(false)

    const nav = $derived(buildNav($serverInfo))
    const active = $derived(findActive(nav, app, route))
    const sections = $derived(
        (['access', 'admin', 'settings'] as NavSection[])
            .map(section => ({
                section,
                items: nav.filter(i => i.section === section),
            }))
            .filter(s => s.items.length),
    )
    const crumbSection = $derived(
        active
            ? active.section === 'access'
                ? 'Access'
                : 'Admin'
            : app === 'admin'
              ? 'Admin'
              : 'Access',
    )
    const crumbTitle = $derived(pageTitle ?? active?.label ?? '')
    const roleText = $derived(
        $serverInfo?.adminPermissions &&
            Object.values($serverInfo.adminPermissions).some(Boolean)
            ? 'admin'
            : $serverInfo?.authorizedViaTicket
              ? 'ticket'
              : 'user',
    )

    $effect(() => {
        const mq = window.matchMedia('(max-width: 860px)')
        const update = () => {
            isMobile = mq.matches
            if (!isMobile) {
                navOpen = false
            }
        }
        update()
        mq.addEventListener('change', update)
        return () => mq.removeEventListener('change', update)
    })

    $effect(() => {
        // close the mobile drawer whenever the route changes
        void route
        navOpen = false
    })

    function onKeydown(e: KeyboardEvent) {
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
            e.preventDefault()
            paletteOpen = !paletteOpen
        }
    }

    function openPalette() {
        navOpen = false
        paletteOpen = true
    }

    function isActive(item: NavItem) {
        return active?.id === item.id
    }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="shell">
    {#if isMobile && navOpen}
        <!-- biome-ignore lint/a11y/noStaticElementInteractions: backdrop click closes the overlay; Esc is handled too -->
        <div
            class="nav-backdrop"
            onclick={() => (navOpen = false)}
            role="presentation"
        ></div>
    {/if}

    <aside
        class="sidebar"
        class:mobile={isMobile}
        class:open={navOpen}
        aria-label="Main navigation"
    >
        <div class="brand">
            {#if $serverInfo?.logoEtag}
                <a href="/@warpgate" class="custom-logo">
                    <img src={logoUrl($serverInfo.logoEtag)} alt="Logo">
                </a>
            {:else}
                <a href="/@warpgate" class="brand-link">
                    <span class="brand-tile">W</span>
                    <span class="brand-name">Warpgate</span>
                </a>
            {/if}
            {#if isMobile}
                <button
                    type="button"
                    class="icon-btn"
                    onclick={() => (navOpen = false)}
                    aria-label="Close menu"
                >
                    <X size={18} />
                </button>
            {/if}
        </div>

        <button type="button" class="search-btn" onclick={openPalette}>
            <Search size={15} />
            <span>Search or jump to…</span>
            <kbd>⌘K</kbd>
        </button>

        {#each sections as { section, items } (section)}
            <div class="section-label">{SECTION_LABELS[section]}</div>
            {#each items as item (item.id)}
                {@const Icon = item.icon}
                <a
                    class="nav-item"
                    class:active={isActive(item)}
                    href={navHref(item)}
                >
                    <Icon size={17} />
                    <span class="label">{item.label}</span>
                    {#if item.id === 'sessions' && sessionBadge}
                        <span class="badge-count">{sessionBadge}</span>
                    {/if}
                </a>
            {/each}
        {/each}

        <div class="spacer"></div>

        {#if $serverInfo?.username}
            <div class="user">
                <div class="avatar">{initials($serverInfo.username)}</div>
                <a class="who" href="/@warpgate#/profile">
                    <div class="name">{$serverInfo.username}</div>
                    <div class="role">
                        {roleText}
                        {#if $serverInfo.version}
                            · {$serverInfo.version}
                        {/if}
                    </div>
                </a>
                {#if $serverInfo.localLogoutDisabled}
                    <button
                        type="button"
                        class="icon-btn"
                        onclick={singleLogout}
                        title="Log out everywhere"
                        aria-label="Log out everywhere"
                    >
                        <LogOut size={17} />
                    </button>
                {:else}
                    <button
                        type="button"
                        class="icon-btn"
                        onclick={logout}
                        title="Sign out"
                        aria-label="Sign out"
                    >
                        <LogOut size={17} />
                    </button>
                {/if}
            </div>
            {#if $serverInfo.authorizedViaSsoWithSingleLogout &&
                !$serverInfo.localLogoutDisabled}
                <button type="button" class="sso-logout" onclick={singleLogout}>
                    Log out everywhere
                </button>
            {/if}
        {/if}
    </aside>

    <main class="main">
        <div class="topbar">
            {#if isMobile}
                <button
                    type="button"
                    class="icon-btn menu"
                    onclick={() => (navOpen = true)}
                    aria-label="Menu"
                >
                    <Menu size={20} />
                </button>
            {/if}
            <div class="crumbs">
                <span>{crumbSection}</span>
                {#if crumbTitle}
                    <ChevronRight size={14} />
                    <span class="current">{crumbTitle}</span>
                {/if}
            </div>
            <RequestsButton collapsed />
            {#if isMobile}
                <button
                    type="button"
                    class="icon-btn"
                    onclick={openPalette}
                    aria-label="Search"
                >
                    <Search size={18} />
                </button>
            {/if}
            <ThemeToggle />
        </div>

        <div class="content" class:wide>
            {@render children()}
        </div>
    </main>
</div>

<CommandPalette bind:open={paletteOpen} />
<Toaster />

<style lang="scss">
    .shell {
        display: flex;
        min-height: 100vh;
        position: relative;
    }

    .nav-backdrop {
        position: fixed;
        inset: 0;
        background: var(--wg-backdrop);
        z-index: 1030;
    }

    .sidebar {
        width: 252px;
        flex: none;
        position: sticky;
        top: 0;
        height: 100vh;
        background: var(--wg-surface);
        border-right: 1px solid var(--wg-line);
        display: flex;
        flex-direction: column;
        gap: 2px;
        padding: 16px 12px;
        overflow: auto;

        > * {
            flex-shrink: 0;
        }

        &.mobile {
            position: fixed;
            left: 0;
            top: 0;
            bottom: 0;
            width: 284px;
            z-index: 1040;
            padding: 14px 12px;
            transform: translateX(-105%);
            transition: transform 0.22s ease;

            &.open {
                transform: none;
                box-shadow: 20px 0 60px -20px rgba(0, 0, 0, 0.4);
            }
        }
    }

    .brand {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 4px 8px 14px;
    }

    .brand-link {
        display: flex;
        align-items: center;
        gap: 10px;
        flex: 1;
        color: var(--wg-text);
        text-decoration: none !important;
    }

    .brand-tile {
        width: 30px;
        height: 30px;
        border-radius: 9px;
        background: var(--wg-text);
        color: var(--wg-bg);
        display: grid;
        place-items: center;
        font: 600 14px var(--wg-mono);
    }

    .brand-name {
        font: 600 16px var(--wg-sans);
        letter-spacing: -0.01em;
    }

    .custom-logo {
        flex: 1;

        img {
            display: block;
            height: 30px;
            max-width: 180px;
            object-fit: contain;
            object-position: left center;
        }
    }

    .search-btn {
        display: flex;
        align-items: center;
        gap: 10px;
        height: 38px;
        padding: 0 10px;
        margin-bottom: 14px;
        border-radius: 9px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-bg);
        color: var(--wg-muted);
        font: 400 14px var(--wg-sans);
        cursor: pointer;
        text-align: left;

        span {
            flex: 1;
        }

        kbd {
            font: 500 11px var(--wg-mono);
            padding: 2px 6px;
            border: 1px solid var(--wg-line-strong);
            border-radius: 5px;
            background: transparent;
            color: var(--wg-muted);
        }
    }

    .section-label {
        font: 600 11px var(--wg-sans);
        letter-spacing: 0.06em;
        text-transform: uppercase;
        color: var(--wg-muted);
        padding: 18px 10px 6px;

        &:first-of-type {
            padding-top: 6px;
        }
    }

    .nav-item {
        display: flex;
        align-items: center;
        gap: 10px;
        width: 100%;
        min-height: 38px;
        padding: 0 10px;
        border-radius: 9px;
        color: var(--wg-text);
        font: 500 14px var(--wg-sans);
        text-decoration: none !important;

        :global(svg) {
            opacity: 0.85;
            flex: none;
        }

        .label {
            flex: 1;
            min-width: 0;
        }

        &:hover {
            background: var(--wg-surface2);
        }

        &.active {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }
    }

    .badge-count {
        font: 600 11px var(--wg-mono);
        padding: 2px 7px;
        border-radius: 99px;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
    }

    .spacer {
        flex: 1;
        min-height: 12px;
    }

    .user {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 10px;
        border-top: 1px solid var(--wg-line);
        margin-top: 12px;
    }

    .avatar {
        width: 34px;
        height: 34px;
        flex: none;
        border-radius: 99px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
        display: grid;
        place-items: center;
        font: 600 13px var(--wg-sans);
    }

    .who {
        flex: 1;
        min-width: 0;
        color: var(--wg-text);
        text-decoration: none !important;

        .name {
            font: 600 14px var(--wg-sans);
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }

        .role {
            font: 400 12px var(--wg-mono);
            color: var(--wg-muted);
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }
    }

    .sso-logout {
        border: 0;
        background: none;
        color: var(--wg-muted);
        font: 400 12px var(--wg-sans);
        padding: 0 10px 4px;
        text-align: left;
        cursor: pointer;

        &:hover {
            color: var(--wg-text);
        }
    }

    .icon-btn {
        display: grid;
        place-items: center;
        width: 36px;
        height: 36px;
        flex: none;
        border-radius: 9px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }

        &.menu {
            margin-left: -8px;
            color: var(--wg-text);
        }
    }

    .main {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
    }

    .topbar {
        position: sticky;
        top: 0;
        z-index: 1020;
        display: flex;
        align-items: center;
        gap: 8px;
        height: 60px;
        padding: 0 clamp(14px, 3vw, 28px);
        background: color-mix(in oklch, var(--wg-bg) 85%, transparent);
        backdrop-filter: blur(10px);
        border-bottom: 1px solid var(--wg-line);
    }

    .crumbs {
        display: flex;
        align-items: center;
        gap: 8px;
        flex: 1;
        min-width: 0;
        font: 500 14px var(--wg-sans);
        color: var(--wg-muted);

        :global(svg) {
            opacity: 0.6;
            flex: none;
        }

        .current {
            color: var(--wg-text);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }
    }

    .content {
        flex: 1;
        width: 100%;
        max-width: var(--wg-content-max);
        margin: 0 auto;
        padding: clamp(18px, 4vw, 36px) clamp(14px, 3vw, 28px) 64px;
        display: flex;
        flex-direction: column;
        min-width: 0;

        &.wide {
            max-width: none;
        }
    }
</style>
