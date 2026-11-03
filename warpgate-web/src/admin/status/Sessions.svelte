<script lang="ts">
    import { ArrowRight, ChevronRight, Eye, Power } from '@lucide/svelte'
    import { Input } from '@sveltestrap/sveltestrap'
    import {
        api,
        type Recording,
        type UserSessionSnapshot,
    } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { autosave } from 'common/autosave'
    import EmptyState from 'common/EmptyState.svelte'
    import GettingStarted from 'common/GettingStarted.svelte'
    import ItemList, {
        type LoadOptions,
        type PaginatedResponse,
    } from 'common/ItemList.svelte'
    import { PROTOCOL_PROPERTIES } from 'common/protocols'
    import RelativeDate from 'common/RelativeDate.svelte'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { showToast } from 'common/ui/toast'
    import { serverInfo } from 'gateway/lib/store'
    import {
        combineLatest,
        from,
        fromEvent,
        merge,
        type Observable,
        switchMap,
        timer,
    } from 'rxjs'
    import { onDestroy } from 'svelte'
    import { link } from 'svelte-spa-router'
    import PermissionGate from '../lib/PermissionGate.svelte'
    import { adminPermissions } from '../lib/store'
    import {
        displayedTargetSessions,
        initials,
        isWatchable,
        recordingLink,
        sessionDuration,
        targetKind,
    } from './sessionHelpers'

    let [showActiveOnly, showActiveOnly$] = autosave(
        'sessions-list:show-active-only',
        false,
    )
    let [showLoggedInOnly, showLoggedInOnly$] = autosave(
        'sessions-list:show-logged-in-only',
        true,
    )

    let activeSessionCount: number | undefined = $state()
    // The recording a live session can be watched through, per user session id
    let liveRecordings: Record<string, Recording | undefined> = $state({})
    // Ticks so live durations keep counting
    let now = $state(new Date())

    let socket = new WebSocket(
        `wss://${location.host}/@warpgate/admin/api/sessions/changes`,
    )
    let sessionChanges$ = fromEvent(socket, 'message')
    onDestroy(() => socket.close())

    function loadSessions(
        opt: LoadOptions,
    ): Observable<PaginatedResponse<UserSessionSnapshot>> {
        if (!$adminPermissions.sessionsView) {
            // return empty observable
            return from(Promise.resolve({ items: [], offset: 0, total: 0 }))
        }
        return combineLatest([
            showActiveOnly$,
            showLoggedInOnly$,
            merge(timer(0, 60000), sessionChanges$),
        ]).pipe(
            switchMap(([activeOnly, loggedInOnly]) => {
                api.getSessions({
                    activeOnly: true,
                    limit: 1,
                }).then(response => {
                    activeSessionCount = response.total
                })
                return from(
                    api
                        .getSessions({
                            activeOnly,
                            loggedInOnly,
                            ...opt,
                        })
                        .then(response => {
                            void findLiveRecordings(response.items)
                            return response
                        }),
                )
            }),
        )
    }

    // Live sessions get a Watch button when one of their open target sessions
    // has a recording the player can tail.
    async function findLiveRecordings(sessions: UserSessionSnapshot[]) {
        if (!$adminPermissions.recordingsView) {
            return
        }
        const live = sessions.filter(
            s => !s.ended && s.targetSessions.some(t => !t.ended),
        )
        const found = await Promise.all(
            live.map(async s => {
                try {
                    const recordings = await api.getSessionRecordings({
                        id: s.id,
                    })
                    const openTargets = new Set(
                        s.targetSessions.filter(t => !t.ended).map(t => t.id),
                    )
                    const candidates = recordings
                        .filter(
                            r =>
                                !r.ended &&
                                isWatchable(r) &&
                                openTargets.has(r.sessionId),
                        )
                        .sort(
                            (a, b) => b.started.getTime() - a.started.getTime(),
                        )
                    return [s.id, candidates[0]] as const
                } catch {
                    return [s.id, undefined] as const
                }
            }),
        )
        liveRecordings = Object.fromEntries(found)
    }

    async function _reloadSessions(): Promise<void> {
        activeSessionCount = (await api.getSessions({ activeOnly: true })).total
    }

    async function closeAllSesssions() {
        await api.closeAllSessions()
        showToast('Ended all active sessions')
    }

    async function endSession(session: UserSessionSnapshot) {
        await api.closeSession(session)
        showToast(`Ended ${userLabel(session)}’s session`)
    }

    function userLabel(session: UserSessionSnapshot): string {
        return (
            session.username ??
            (session.ended ? 'Not logged in' : 'Logging in…')
        )
    }

    function canEnd(session: UserSessionSnapshot): boolean {
        return (
            !session.ended &&
            $adminPermissions.sessionsTerminate &&
            !!PROTOCOL_PROPERTIES[session.protocol]?.sessionsCanBeClosed
        )
    }

    const subtitle = $derived.by(() => {
        if (activeSessionCount === undefined) {
            return undefined
        }
        if (!activeSessionCount) {
            return 'Nobody is connected right now.'
        }
        return activeSessionCount === 1
            ? '1 session is active right now.'
            : `${activeSessionCount} sessions are active right now.`
    })

    _reloadSessions()
    const interval = setInterval(_reloadSessions, 1000000)
    const tick = setInterval(() => (now = new Date()), 15000)
    onDestroy(() => {
        clearInterval(interval)
        clearInterval(tick)
    })
</script>

<PermissionGate
    perm="sessionsView"
    message="You have no permission to view sessions."
>
    <PageHeader title="Live sessions" {subtitle}>
        {#snippet actions()}
            {#if activeSessionCount && $adminPermissions.sessionsTerminate}
                <AsyncButton color="danger" click={closeAllSesssions}>
                    <Power size={15} />
                    End all
                </AsyncButton>
            {/if}
        {/snippet}
    </PageHeader>

    {#if $serverInfo?.setupState}
        <GettingStarted setupState={$serverInfo?.setupState} />
    {/if}

    <div class="sessions">
        <ItemList load={loadSessions} pageSize={100}>
            {#snippet header()}
                <div class="filters">
                    <fieldset class="segmented" aria-label="Show">
                        <button
                            type="button"
                            class:active={$showActiveOnly}
                            aria-pressed={$showActiveOnly}
                            onclick={() => ($showActiveOnly = true)}
                        >
                            Active
                        </button>
                        <button
                            type="button"
                            class:active={!$showActiveOnly}
                            aria-pressed={!$showActiveOnly}
                            onclick={() => ($showActiveOnly = false)}
                        >
                            All
                        </button>
                    </fieldset>
                    <Input
                        type="switch"
                        label="Logged in only"
                        bind:checked={$showLoggedInOnly}
                    />
                </div>
            {/snippet}

            {#snippet empty()}
                <EmptyState
                    title={$showActiveOnly
                        ? 'No active sessions'
                        : 'No sessions yet'}
                />
            {/snippet}

            {#snippet item(session)}
                {@const targets = displayedTargetSessions(session)}
                {@const first = targets[0]}
                {@const kind = targetKind(first?.target)}
                {@const watch = liveRecordings[session.id]}
                <div
                    class="list-group-item session-row"
                    class:ended={!!session.ended}
                >
                    <a
                        class="who"
                        href="/status/sessions/{session.id}"
                        use:link
                    >
                        <div class="avatar" aria-hidden="true">
                            {initials(session.username)}
                        </div>
                        <div class="text">
                            <div class="line">
                                <strong class:muted={!session.username}>
                                    {userLabel(session)}
                                </strong>
                                {#if first}
                                    <ArrowRight
                                        size={14}
                                        class="arrow"
                                        aria-hidden="true"
                                    />
                                    <span class="target">
                                        {first.target?.name ?? 'deleted target'}
                                    </span>
                                    {#if targets.length > 1}
                                        <span class="more">
                                            +{targets.length - 1}
                                        </span>
                                    {/if}
                                {/if}
                                {#if kind}
                                    <KindBadge {kind} />
                                {:else}
                                    <span class="protocol">
                                        {session.protocol}
                                    </span>
                                {/if}
                            </div>
                            <div class="meta">
                                Started <RelativeDate date={session.started} />
                                · {sessionDuration(session, now)}
                                · from
                                <span class="mono"
                                    >{session.remoteAddress}</span
                                >
                            </div>
                        </div>
                    </a>

                    {#if !session.ended}
                        <div class="live">
                            <span class="dot wg-pulse"></span>
                            Live
                        </div>
                    {:else}
                        <div class="ended-at">
                            Ended <RelativeDate date={session.ended} />
                        </div>
                    {/if}

                    <div class="actions">
                        {#if watch}
                            <a
                                class="btn btn-secondary btn-sm"
                                href={recordingLink(watch, session.id)}
                                use:link
                            >
                                <Eye size={14} />
                                Watch
                            </a>
                        {/if}
                        {#if canEnd(session)}
                            <AsyncButton
                                color="danger"
                                size="sm"
                                click={() => endSession(session)}
                            >
                                <Power size={14} />
                                End
                            </AsyncButton>
                        {/if}
                        {#if !watch && !canEnd(session)}
                            <a
                                class="btn btn-ghost btn-sm btn-icon"
                                href="/status/sessions/{session.id}"
                                aria-label="Session details"
                                use:link
                            >
                                <ChevronRight size={16} />
                            </a>
                        {/if}
                    </div>
                </div>
            {/snippet}
        </ItemList>
    </div>
</PermissionGate>

<style lang="scss">
    .sessions :global(.list-group) {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        overflow: hidden;
    }

    .filters {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px 18px;

        :global(.form-check) {
            margin: 0;
            font-size: 14px;
        }
    }

    .segmented {
        border: 0;
        margin: 0;
        min-width: 0;
        display: inline-flex;
        padding: 3px;
        gap: 2px;
        background: var(--wg-surface2);
        border-radius: var(--wg-radius);

        button {
            height: 30px;
            padding: 0 14px;
            border: 0;
            border-radius: 7px;
            background: transparent;
            color: var(--wg-muted);
            font: 500 13px var(--wg-sans);
            cursor: pointer;

            &.active {
                background: var(--wg-surface);
                color: var(--wg-text);
                box-shadow: var(--wg-shadow);
            }
        }
    }

    .session-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 12px 20px;
        padding: 14px 18px;
        border-color: var(--wg-line);
    }

    .who {
        display: flex;
        align-items: center;
        gap: 12px;
        flex: 1 1 280px;
        min-width: 0;
        color: inherit;
        text-decoration: none !important;

        &:hover strong {
            text-decoration: underline;
        }
    }

    .avatar {
        width: 36px;
        height: 36px;
        border-radius: 99px;
        background: var(--wg-surface2);
        display: grid;
        place-items: center;
        font: 600 13px var(--wg-sans);
        flex: none;
    }

    .text {
        min-width: 0;
    }

    .line {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 4px 8px;
        font-size: 15px;

        strong {
            font-weight: 600;
            overflow-wrap: anywhere;
        }

        .muted {
            color: var(--wg-muted);
            font-weight: 500;
        }

        :global(.arrow) {
            color: var(--wg-muted);
            flex: none;
        }
    }

    .target {
        font: 500 14px var(--wg-mono);
        overflow-wrap: anywhere;
    }

    .more,
    .protocol {
        font: 500 12px var(--wg-mono);
        color: var(--wg-muted);
    }

    .meta {
        font-size: 13px;
        color: var(--wg-muted);
        margin-top: 3px;
    }

    .mono {
        font-family: var(--wg-mono);
    }

    .live {
        display: flex;
        align-items: center;
        gap: 6px;
        color: var(--wg-ok);
        font: 500 12px var(--wg-sans);

        .dot {
            width: 7px;
            height: 7px;
            border-radius: 99px;
            background: var(--wg-ok);
            animation: wgpulse 1.6s infinite;
        }
    }

    .ended-at {
        font-size: 12px;
        color: var(--wg-muted);
    }

    .actions {
        display: flex;
        gap: 8px;
        margin-left: auto;

        :global(.btn-sm) {
            min-height: 34px;
        }
    }
</style>
