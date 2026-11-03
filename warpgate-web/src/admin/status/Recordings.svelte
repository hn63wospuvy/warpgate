<script lang="ts">
    import { ChevronRight, Download, Play, Search } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import {
        api,
        type Recording,
        RecordingKind,
        type TargetSessionSnapshot,
        type UserSessionSnapshot,
    } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import DelayedSpinner from 'common/DelayedSpinner.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import {
        type RecordingMetadata,
        recordingMetadataToFieldSet,
        recordingTypeLabel,
    } from 'common/recordings'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import { kindLabel } from 'common/ui/kinds'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { untrack } from 'svelte'
    import { link } from 'svelte-spa-router'
    import { formatSpan, recordingLink, targetKind } from './sessionHelpers'

    // There is no admin endpoint listing recordings, so the list is assembled
    // from sessions (newest first) and each session's recordings, a batch of
    // sessions at a time.
    const SESSION_BATCH = 25
    // Keep fetching batches until at least this many rows arrived (sessions
    // without recordings, e.g. HTTP, would otherwise make for short pages).
    const MIN_ROWS_PER_LOAD = 20
    const MAX_BATCHES_PER_LOAD = 8

    interface Row {
        recording: Recording
        session: UserSessionSnapshot
        targetSession?: TargetSessionSnapshot
        haystack: string
    }

    let rows: Row[] = $state([])
    let sessionOffset = 0
    let sessionTotal = $state<number | undefined>()
    let loading = $state(false)
    let error: string | undefined = $state()
    let query = $state('')

    const canList = $derived(
        $adminPermissions.recordingsView && $adminPermissions.sessionsView,
    )
    const hasMore = $derived(
        sessionTotal === undefined || sessionOffset < sessionTotal,
    )

    const visibleRows = $derived.by(() => {
        const q = query.trim().toLowerCase()
        return q ? rows.filter(r => r.haystack.includes(q)) : rows
    })

    function parseMetadata(recording: Recording): RecordingMetadata | null {
        try {
            return JSON.parse(recording.metadata)
        } catch {
            return null
        }
    }

    function makeRow(recording: Recording, session: UserSessionSnapshot): Row {
        const targetSession = session.targetSessions.find(
            t => t.id === recording.sessionId,
        )
        const kind = targetKind(targetSession?.target)
        const metadata = parseMetadata(recording)
        const haystack = [
            session.username,
            targetSession?.target?.name,
            kind ? kindLabel(kind) : session.protocol,
            recordingTypeLabel(recording),
            session.remoteAddress,
            ...(metadata
                ? recordingMetadataToFieldSet(metadata).map(f => f[1])
                : []),
        ]
            .filter(Boolean)
            .join(' ')
            .toLowerCase()
        return { recording, session, targetSession, haystack }
    }

    async function loadMore() {
        if (loading || !hasMore) {
            return
        }
        loading = true
        error = undefined
        try {
            let added = 0
            for (
                let batch = 0;
                batch < MAX_BATCHES_PER_LOAD &&
                added < MIN_ROWS_PER_LOAD &&
                (sessionTotal === undefined || sessionOffset < sessionTotal);
                batch++
            ) {
                const page = await api.getSessions({
                    offset: sessionOffset,
                    limit: SESSION_BATCH,
                    loggedInOnly: true,
                })
                sessionTotal = page.total
                sessionOffset += page.items.length
                if (!page.items.length) {
                    sessionTotal = sessionOffset
                    break
                }
                const perSession = await Promise.all(
                    page.items.map(session =>
                        api
                            .getSessionRecordings({ id: session.id })
                            .then(recordings =>
                                recordings.map(r => makeRow(r, session)),
                            )
                            .catch(() => [] as Row[]),
                    ),
                )
                const newRows = perSession
                    .flat()
                    .filter(
                        r => !rows.some(x => x.recording.id === r.recording.id),
                    )
                    .sort(
                        (a, b) =>
                            b.recording.started.getTime() -
                            a.recording.started.getTime(),
                    )
                rows = [...rows, ...newRows]
                added += newRows.length
            }
        } catch (e) {
            error = await stringifyError(e)
        } finally {
            loading = false
        }
    }

    // First load, once the permissions are known
    $effect(() => {
        if (canList) {
            untrack(() => {
                if (sessionTotal === undefined && !loading && !error) {
                    void loadMore()
                }
            })
        }
    })

    function duration(recording: Recording): string | null {
        return recording.ended
            ? formatSpan(
                  recording.ended.getTime() - recording.started.getTime(),
              )
            : null
    }
</script>

<PageHeader
    title="Recordings"
    subtitle="Replay any past session. Search by user, target or session type."
/>

{#if !$adminPermissions.recordingsView}
    <Alert color="warning">You have no permission to view recordings.</Alert>
{:else if !$adminPermissions.sessionsView}
    <Alert color="warning">
        Recordings are listed per session, which needs the permission to view
        sessions. Open a recording from a link instead.
    </Alert>
{:else}
    <div class="search">
        <Search size={16} aria-hidden="true" />
        <input
            type="search"
            class="form-control"
            placeholder="Search recordings"
            aria-label="Search recordings"
            bind:value={query}
        >
    </div>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    {#if !rows.length && loading}
        <DelayedSpinner />
    {:else if !rows.length && !hasMore}
        <EmptyState
            title="No recordings yet"
            hint="Sessions are recorded when recording is enabled for their protocol."
        />
    {:else}
        {#if visibleRows.length}
            <div class="list wg-surface">
                {#each visibleRows as row (row.recording.id)}
                    {@const kind = targetKind(row.targetSession?.target)}
                    {@const dur = duration(row.recording)}
                    <a
                        class="rec-row"
                        href={recordingLink(row.recording, row.session.id)}
                        use:link
                    >
                        <div class="tile" aria-hidden="true">
                            {#if row.recording.kind === RecordingKind.Traffic}
                                <Download size={16} />
                            {:else}
                                <Play size={16} />
                            {/if}
                        </div>
                        <div class="main">
                            <div class="line">
                                <span class="target">
                                    {row.targetSession?.target?.name ??
                                        row.session.protocol}
                                </span>
                                {#if kind}
                                    <KindBadge {kind} />
                                {/if}
                                <span class="type">
                                    {recordingTypeLabel(row.recording)}
                                </span>
                            </div>
                            <div class="sub">
                                {row.session.username ?? 'unknown user'}
                                ·
                                {row.recording.started.toLocaleString()}
                            </div>
                        </div>
                        <div class="stats">
                            {#if dur}
                                <span>{dur}</span>
                            {:else}
                                <span class="live">
                                    <span class="dot wg-pulse"></span>Live
                                </span>
                            {/if}
                        </div>
                        <ChevronRight size={16} class="chev" />
                    </a>
                {/each}
            </div>
        {:else}
            <div class="no-match wg-surface">
                No loaded recordings match “{query}”.
                {#if hasMore}
                    Load older sessions to search further.
                {/if}
            </div>
        {/if}

        {#if hasMore}
            <div class="more">
                <button
                    type="button"
                    class="btn btn-secondary"
                    disabled={loading}
                    onclick={loadMore}
                >
                    {loading ? 'Loading…' : 'Load older recordings'}
                </button>
            </div>
        {/if}
    {/if}
{/if}

<style lang="scss">
    .search {
        position: relative;
        display: flex;
        align-items: center;
        max-width: 460px;
        margin-bottom: 16px;

        :global(svg) {
            position: absolute;
            left: 12px;
            color: var(--wg-muted);
            pointer-events: none;
        }

        input {
            height: 42px;
            padding-left: 38px;
            font-size: 15px;
        }
    }

    .list {
        overflow: hidden;
    }

    .rec-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px 20px;
        padding: 14px 18px;
        border-bottom: 1px solid var(--wg-line);
        color: var(--wg-text);
        text-decoration: none !important;

        &:last-child {
            border-bottom: 0;
        }

        &:hover {
            background: var(--wg-surface2);
        }

        :global(.chev) {
            color: var(--wg-muted);
            flex: none;
        }
    }

    .tile {
        width: 38px;
        height: 38px;
        border-radius: 10px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
        display: grid;
        place-items: center;
        flex: none;
    }

    .main {
        flex: 1 1 220px;
        min-width: 0;
    }

    .line {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 4px 8px;
    }

    .target {
        font: 600 14px var(--wg-mono);
        overflow-wrap: anywhere;
    }

    .type {
        font-size: 12px;
        color: var(--wg-muted);
    }

    .sub {
        font-size: 13px;
        color: var(--wg-muted);
        margin-top: 3px;
    }

    .stats {
        display: flex;
        gap: 18px;
        font: 400 13px var(--wg-mono);
        color: var(--wg-muted);
        margin-left: auto;
    }

    .live {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        color: var(--wg-ok);
        font: 500 12px var(--wg-sans);

        .dot {
            width: 7px;
            height: 7px;
            border-radius: 99px;
            background: currentColor;
            animation: wgpulse 1.6s infinite;
        }
    }

    .no-match {
        padding: 32px;
        text-align: center;
        color: var(--wg-muted);
    }

    .more {
        display: flex;
        justify-content: center;
        margin: 16px 0;
    }
</style>
