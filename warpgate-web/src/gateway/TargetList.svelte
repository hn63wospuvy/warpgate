<script lang="ts">
    import 'core-js/actual/map/group-by'

    import {
        ChevronDown,
        ChevronRight,
        Inbox,
        Search,
        SlidersHorizontal,
    } from '@lucide/svelte'
    import {
        Alert,
        Dropdown,
        DropdownItem,
        DropdownMenu,
        DropdownToggle,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
        Tooltip,
    } from '@sveltestrap/sveltestrap'
    import DelayedSpinner from 'common/DelayedSpinner.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import GettingStarted from 'common/GettingStarted.svelte'
    import {
        orderForGroupedList,
        type ResolvedGroup,
        resolveGroup,
    } from 'common/groups'
    import { routeQueryParams } from 'common/helpers'
    import { kindLabel } from 'common/ui/kinds'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import {
        api,
        TargetKind,
        type TargetSnapshot,
        type WorkspaceSessionInfo,
    } from 'gateway/lib/api'
    import { untrack } from 'svelte'
    import { get } from 'svelte/store'
    import { replace, router } from 'svelte-spa-router'
    import {
        collapsedTargetGroups,
        openTargetsInNewTab,
        openTargetsInNewTabForced,
        serverInfo,
        setOpenTargetsInNewTab,
    } from './lib/store'
    import { openWebDesktopSession, openWebSshSession } from './lib/webSessions'
    import { listSessions } from './lib/workspaceSessions'
    import SessionList from './session/SessionList.svelte'
    import ConnectionSheet from './targets/ConnectionSheet.svelte'
    import TargetCard from './targets/TargetCard.svelte'
    import {
        FILTERS,
        type FilterId,
        greeting,
        openWebDbSession,
        type PrimaryAction,
        urlForTarget,
    } from './targets/targetActions'

    let targets: TargetSnapshot[] | undefined = $state()
    let loadError: string | undefined = $state()
    let query = $state('')
    let filter: FilterId = $state('all')

    // The target whose connection sheet is open
    let sheetTarget: TargetSnapshot | undefined = $state()
    // The target an in-browser session is being opened for. Opening one can
    // take as long as an administrator takes to approve it, and until then
    // there is nothing else on screen to say the click did anything.
    let openingTarget: TargetSnapshot | undefined = $state()
    let openError: string | undefined = $state()

    const webClientsEnabled = $derived($serverInfo?.webClientsEnabled ?? true)
    const ticketRequestsEnabled = $derived(
        $serverInfo?.ticketSelfServiceEnabled ?? false,
    )

    // The user's saved sessions and those shared with them
    let sessions: WorkspaceSessionInfo[] = $state([])
    // The target whose sessions are being picked from
    let pickerTarget: TargetSnapshot | undefined = $state()
    const pickerSessions = $derived(
        pickerTarget
            ? sessions.filter(s => s.targetId === pickerTarget?.id)
            : [],
    )

    async function loadSessions() {
        try {
            sessions = await listSessions()
        } catch {
            // the list is a convenience; targets still work without it
            sessions = []
        }
    }

    async function load() {
        void loadSessions()
        try {
            targets = orderForGroupedList(await api.getTargets({}), undefined, {
                groupId: t => t.group?.id,
                groupName: t => t.group?.name ?? '',
                name: t => t.name,
            })
        } catch (err) {
            loadError = await stringifyError(err)
        }
    }

    load()

    // `?target=<name>` (used by the command palette) opens that target's sheet
    $effect(() => {
        const name = new URLSearchParams(router.querystring ?? '').get('target')
        const list = targets
        if (!name || !list) {
            return
        }
        untrack(() => {
            const match = list.find(t => t.name === name)
            if (match) {
                sheetTarget = match
            }
        })
    })

    function closeSheet() {
        sheetTarget = undefined
        if (routeQueryParams().has('target')) {
            replace('/')
        }
    }

    const filterCounts = $derived(
        FILTERS.map(f => ({
            ...f,
            count: (targets ?? []).filter(t => f.kinds.includes(t.kind)).length,
        })).filter(f => f.count > 0),
    )

    const normalizedQuery = $derived(query.trim().toLowerCase())

    const visibleTargets = $derived.by(() => {
        const kinds = FILTERS.find(f => f.id === filter)?.kinds
        return (targets ?? []).filter(t => {
            if (kinds && !kinds.includes(t.kind)) {
                return false
            }
            if (!normalizedQuery) {
                return true
            }
            return [
                t.name,
                t.description,
                t.group?.name,
                t.externalHost,
                kindLabel(t.kind),
            ].some(v => v?.toLowerCase().includes(normalizedQuery))
        })
    })

    const searching = $derived(!!normalizedQuery || filter !== 'all')

    const groups = $derived.by(() => {
        const result: {
            group: ResolvedGroup
            items: TargetSnapshot[]
        }[] = []
        for (const target of visibleTargets) {
            const group = resolveGroup(target.group)
            const last = result.at(-1)
            if (last?.group.id === group.id) {
                last.items.push(target)
            } else {
                result.push({ group, items: [target] })
            }
        }
        return result
    })

    // Collapsing only makes sense with several groups and no active filter,
    // so that matches can't hide inside a collapsed group
    const collapsible = $derived(groups.length > 1 && !searching)

    function isCollapsed(id: string): boolean {
        return collapsible && $collapsedTargetGroups.includes(id)
    }

    function toggleGroup(id: string) {
        const present = groups.map(g => g.group.id)
        const current = $collapsedTargetGroups
        const next = current.includes(id)
            ? current.filter(k => k !== id)
            : [...current, id]
        collapsedTargetGroups.set(next.filter(k => present.includes(k)))
    }

    // A target that needs administrator approval holds this until someone
    // decides, and answers 403 if they say no — so it needs both a sign that
    // it is in progress and somewhere for the refusal to land.
    async function openInBrowser(
        target: TargetSnapshot,
        open: () => void | Promise<void>,
    ) {
        openError = undefined
        openingTarget = target
        try {
            await open()
        } catch (err) {
            openError = await stringifyError(err)
        } finally {
            openingTarget = undefined
        }
    }

    /** Resume one of the target's sessions, or start one if it has none */
    function openWithSessions(target: TargetSnapshot, start: () => void) {
        if (sessions.some(s => s.targetId === target.id)) {
            pickerTarget = target
            return
        }
        start()
    }

    function newSession(target: TargetSnapshot) {
        pickerTarget = undefined
        if (target.kind === TargetKind.Ssh) {
            void openInBrowser(target, () => openWebSshSession(target.id))
        } else {
            void openInBrowser(target, () => openWebDbSession(target))
        }
    }

    function openWebSsh(target: TargetSnapshot) {
        openWithSessions(target, () =>
            openInBrowser(target, () => openWebSshSession(target.id)),
        )
    }

    function openWebDesktop(target: TargetSnapshot) {
        void openInBrowser(target, () => openWebDesktopSession(target.id))
    }

    function openWebDb(target: TargetSnapshot) {
        openWithSessions(target, () =>
            openInBrowser(target, () => openWebDbSession(target)),
        )
    }

    function openHttp(target: TargetSnapshot) {
        const url = urlForTarget(target)
        if (!url) {
            return
        }
        // Honour the opt-in preference to open web apps in a new tab so the
        // target list isn't lost
        if (get(openTargetsInNewTab)) {
            window.open(url, '_blank')
        } else {
            location.href = url
        }
    }

    function runPrimary(target: TargetSnapshot, action: PrimaryAction) {
        switch (action.kind) {
            case 'http':
                openHttp(target)
                break
            case 'web-ssh':
                openWebSsh(target)
                break
            case 'web-desktop':
                openWebDesktop(target)
                break
            case 'web-db':
                openWebDb(target)
                break
            default:
                sheetTarget = target
        }
    }

    const hasSsh = $derived(
        (targets ?? []).some(t => t.kind === TargetKind.Ssh),
    )
</script>

<PageHeader
    title={`${greeting()}${$serverInfo?.username ? `, ${$serverInfo.username}` : ''}`}
    subtitle={webClientsEnabled && hasSsh
        ? 'Pick a target to connect. SSH targets open right in your browser.'
        : 'Pick a target to connect.'}
>
    {#snippet actions()}
        {#if ticketRequestsEnabled}
            <a class="btn btn-secondary" href="#/ticket-requests">
                <Inbox size={16} />
                Request access
            </a>
        {/if}
        <Dropdown>
            <DropdownToggle
                class="btn-icon"
                color="secondary"
                aria-label="List preferences"
                title="Preferences"
            >
                <SlidersHorizontal size={16} />
            </DropdownToggle>
            <DropdownMenu end>
                <div class="dropdown-header">Preferences</div>
                <DropdownItem toggle={false}>
                    <!-- A disabled input doesn't emit the pointer events the
                    tooltip needs, so the wrapper carries the target id. -->
                    <div id="openTargetsInNewTabSwitch">
                        <Input
                            type="switch"
                            checked={$openTargetsInNewTab}
                            disabled={$openTargetsInNewTabForced}
                            label="Open targets in a new tab"
                            onchange={e =>
                                setOpenTargetsInNewTab(
                                    (e.currentTarget as HTMLInputElement)
                                        .checked,
                                )}
                            onmousedown={e => e.stopPropagation()}
                        />
                    </div>
                    {#if $openTargetsInNewTabForced}
                        <Tooltip
                            delay="250"
                            target="openTargetsInNewTabSwitch"
                            animation
                        >
                            Managed by the administrator
                        </Tooltip>
                    {/if}
                </DropdownItem>
                {#if collapsible}
                    <div class="dropdown-header">Groups</div>
                    <DropdownItem
                        onclick={() =>
                            collapsedTargetGroups.set(
                                groups.map(g => g.group.id),
                            )}
                    >
                        Collapse all
                    </DropdownItem>
                    <DropdownItem onclick={() => collapsedTargetGroups.set([])}>
                        Expand all
                    </DropdownItem>
                {/if}
            </DropdownMenu>
        </Dropdown>
    {/snippet}
</PageHeader>

{#if $serverInfo?.setupState}
    <GettingStarted setupState={$serverInfo?.setupState} />
{/if}

{#if openingTarget}
    <Alert color="info" fade={false}>
        Connecting to {openingTarget.name}. If this target needs approval, it
        will start once an administrator approves it.
    </Alert>
{/if}

{#if openError}
    <Alert color="danger" fade={false}>{openError}</Alert>
{/if}

{#if loadError}
    <Alert color="danger" fade={false}>{loadError}</Alert>
{:else if !targets}
    <DelayedSpinner />
{:else if !targets.length}
    <EmptyState
        title="You don't have access to any targets yet"
        hint={`Ask an administrator to give ${$serverInfo?.username ?? 'your account'} a role with the targets you need.`}
    >
        {#if ticketRequestsEnabled}
            <a class="btn btn-primary" href="#/ticket-requests">
                <Inbox size={16} />
                Request access
            </a>
        {/if}
    </EmptyState>
{:else}
    {#if sessions.length}
        <section class="group sessions-section">
            <div class="group-head">
                <h2>Sessions</h2>
                <span class="count">{sessions.length}</span>
            </div>
            <SessionList
                {sessions}
                onEnded={ended =>
                    (sessions = sessions.filter(s => s.id !== ended.id))}
            />
        </section>
    {/if}

    <div class="toolbar">
        <label class="search">
            <Search size={16} />
            <input
                type="search"
                class="form-control"
                placeholder="Search by name, host or group"
                aria-label="Search targets"
                bind:value={query}
            >
        </label>
        {#if filterCounts.length > 1}
            <div class="chips">
                <button
                    type="button"
                    class="chip"
                    class:active={filter === 'all'}
                    aria-pressed={filter === 'all'}
                    onclick={() => (filter = 'all')}
                >
                    All<span class="count">{targets.length}</span>
                </button>
                {#each filterCounts as chip (chip.id)}
                    <button
                        type="button"
                        class="chip"
                        class:active={filter === chip.id}
                        aria-pressed={filter === chip.id}
                        onclick={() => (filter = chip.id)}
                    >
                        {chip.label}<span class="count">{chip.count}</span>
                    </button>
                {/each}
            </div>
        {/if}
    </div>

    {#each groups as { group, items } (group.id)}
        {@const collapsed = isCollapsed(group.id)}
        <section class="group">
            <div class="group-head">
                {#if collapsible}
                    <button
                        type="button"
                        class="group-toggle"
                        aria-expanded={!collapsed}
                        onclick={() => toggleGroup(group.id)}
                    >
                        {#if collapsed}
                            <ChevronRight size={16} />
                        {:else}
                            <ChevronDown size={16} />
                        {/if}
                        <span
                            class="dot"
                            style:background={`var(--bs-${group.color.toLowerCase()})`}
                            aria-hidden="true"
                        ></span>
                        <h2>{group.name}</h2>
                        <span class="count">{items.length}</span>
                    </button>
                {:else}
                    <span
                        class="dot"
                        style:background={`var(--bs-${group.color.toLowerCase()})`}
                        aria-hidden="true"
                    ></span>
                    <h2>{group.name}</h2>
                    <span class="count">{items.length}</span>
                {/if}
            </div>
            {#if !collapsed}
                <div class="grid">
                    {#each items as target (target.id)}
                        <TargetCard
                            {target}
                            busy={openingTarget?.id === target.id}
                            open={t => (sheetTarget = t)}
                            run={runPrimary}
                        />
                    {/each}
                </div>
            {/if}
        </section>
    {:else}
        <div class="no-match">
            {#if normalizedQuery}
                No targets match “{query.trim()}”.
            {:else}
                No targets of this kind.
            {/if}
        </div>
    {/each}
{/if}

{#if $serverInfo?.setupState && !$serverInfo.setupState.hasTargets}
    <EmptyState
        hint="Once you add targets and assign access, they will appear here"
        title="No other targets yet"
    />
{/if}

{#if pickerTarget}
    {@const target = pickerTarget}
    <Modal isOpen={true} toggle={() => (pickerTarget = undefined)}>
        <ModalHeader toggle={() => (pickerTarget = undefined)}>
            {target.name}
        </ModalHeader>
        <ModalBody>
            <p class="picker-hint">Resume a session, or start a new one.</p>
            <SessionList
                sessions={pickerSessions}
                showTarget={false}
                onOpen={() => (pickerTarget = undefined)}
                onEnded={ended => {
                    sessions = sessions.filter(s => s.id !== ended.id)
                    if (!sessions.some(s => s.targetId === target.id)) {
                        pickerTarget = undefined
                    }
                }}
            />
        </ModalBody>
        <ModalFooter>
            <button
                type="button"
                class="btn btn-secondary"
                onclick={() => (pickerTarget = undefined)}
            >
                Cancel
            </button>
            <button
                type="button"
                class="btn btn-primary"
                onclick={() => newSession(target)}
            >
                New session
            </button>
        </ModalFooter>
    </Modal>
{/if}

{#if sheetTarget}
    <ConnectionSheet
        target={sheetTarget}
        close={closeSheet}
        {openWebSsh}
        {openWebDesktop}
        {openWebDb}
        {openHttp}
    />
{/if}

<style lang="scss">
    .picker-hint {
        color: var(--wg-muted);
        font-size: 13.5px;
    }

    .toolbar {
        display: flex;
        flex-wrap: wrap;
        gap: 10px;
        align-items: center;
        margin-bottom: 24px;
    }

    .search {
        flex: 1 1 260px;
        position: relative;
        display: flex;
        align-items: center;
        margin: 0;
        color: var(--wg-muted);

        :global(svg) {
            position: absolute;
            left: 12px;
            pointer-events: none;
        }

        input {
            width: 100%;
            height: 42px;
            padding: 0 12px 0 38px;
            border-radius: 10px;
            font-size: 15px;
        }
    }

    .chips {
        display: flex;
        gap: 6px;
        flex-wrap: wrap;
    }

    .chip {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 34px;
        padding: 0 12px;
        border-radius: 999px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 500 13px var(--wg-sans);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
        }

        &.active {
            border-color: var(--wg-accent);
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        .count {
            font: 500 11px var(--wg-mono);
            opacity: 0.7;
        }
    }

    .group {
        display: flex;
        flex-direction: column;
        gap: 12px;
        margin-bottom: 24px;
    }

    .group-head,
    .group-toggle {
        display: flex;
        align-items: center;
        gap: 8px;
        min-width: 0;

        h2 {
            margin: 0;
            font: 600 15px var(--wg-sans);
            overflow-wrap: anywhere;
        }

        .count {
            font: 400 13px var(--wg-mono);
            color: var(--wg-muted);
        }
    }

    .group-toggle {
        background: none;
        border: 0;
        padding: 0;
        margin-left: -2px;
        color: var(--wg-text);
        cursor: pointer;
        text-align: left;

        :global(svg) {
            color: var(--wg-muted);
            flex: none;
        }
    }

    .dot {
        width: 8px;
        height: 8px;
        border-radius: 99px;
        flex: none;
    }

    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
        gap: 12px;
    }

    .no-match {
        padding: 48px 16px;
        text-align: center;
        color: var(--wg-muted);
        border: 1px dashed var(--wg-line-strong);
        border-radius: var(--wg-radius-lg);
    }
</style>
