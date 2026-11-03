<script lang="ts">
    import { ChevronRight, Download, Play, Search } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import { api, RecordingKind, type RecordingListItem } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import DelayedSpinner from 'common/DelayedSpinner.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import { recordingTypeLabel } from 'common/recordings'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { formatSize } from 'gateway/web-ssh/format'
    import { untrack } from 'svelte'
    import { link } from 'svelte-spa-router'
    import { formatSpan, recordingLink } from './sessionHelpers'

    const PAGE_SIZE = 50
    const SEARCH_DEBOUNCE_MS = 300

    let items: RecordingListItem[] = $state([])
    let total = $state<number | undefined>()
    let loading = $state(false)
    let error: string | undefined = $state()
    let query = $state('')
    /** The search the loaded items belong to */
    let loadedQuery = $state('')
    // Responses to an outdated search are dropped
    let generation = 0

    const hasMore = $derived(total === undefined || items.length < total)

    async function load(search: string, reset: boolean) {
        const current = ++generation
        loading = true
        error = undefined
        try {
            const page = await api.getRecordings({
                offset: reset ? 0 : items.length,
                limit: PAGE_SIZE,
                search: search || undefined,
            })
            if (current !== generation) {
                return
            }
            const known = new Set(reset ? [] : items.map(i => i.id))
            items = [
                ...(reset ? [] : items),
                ...page.items.filter(i => !known.has(i.id)),
            ]
            total = page.total
            loadedQuery = search
        } catch (e) {
            if (current === generation) {
                error = await stringifyError(e)
            }
        } finally {
            if (current === generation) {
                loading = false
            }
        }
    }

    function loadMore() {
        if (!loading && hasMore) {
            void load(loadedQuery, false)
        }
    }

    // First load once the permission is known, then again whenever the search
    // settles
    $effect(() => {
        if (!$adminPermissions.recordingsView) {
            return
        }
        const search = query.trim()
        const first = untrack(() => total === undefined && !loading)
        const timeout = setTimeout(
            () => void load(search, true),
            first ? 0 : SEARCH_DEBOUNCE_MS,
        )
        return () => clearTimeout(timeout)
    })

    function duration(recording: RecordingListItem): string | null {
        return recording.ended
            ? formatSpan(
                  recording.ended.getTime() - recording.started.getTime(),
              )
            : null
    }
</script>

<PageHeader
    title="Recordings"
    subtitle="Replay any past session. Search by user, target or command."
/>

{#if !$adminPermissions.recordingsView}
    <Alert color="warning">You have no permission to view recordings.</Alert>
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

    {#if !items.length && loading}
        <DelayedSpinner />
    {:else if !items.length && total !== undefined}
        {#if loadedQuery}
            <div class="no-match wg-surface">
                No recordings match “{loadedQuery}”.
            </div>
        {:else}
            <EmptyState
                title="No recordings yet"
                hint="Sessions are recorded when recording is enabled for their protocol."
            />
        {/if}
    {:else if items.length}
        <div class="list wg-surface" class:stale={loading}>
            {#each items as item (item.id)}
                {@const dur = duration(item)}
                <a
                    class="rec-row"
                    href={recordingLink(item, item.userSessionId)}
                    use:link
                >
                    <div class="tile" aria-hidden="true">
                        {#if item.kind === RecordingKind.Traffic}
                            <Download size={16} />
                        {:else}
                            <Play size={16} />
                        {/if}
                    </div>
                    <div class="main">
                        <div class="line">
                            <span class="target">
                                {item.targetName ?? 'Deleted target'}
                            </span>
                            {#if item.targetKind}
                                <KindBadge kind={item.targetKind} />
                            {/if}
                            <span class="type">
                                {recordingTypeLabel(item)}
                            </span>
                        </div>
                        <div class="sub">
                            {item.username ?? 'unknown user'}
                            ·
                            {item.started.toLocaleString()}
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
                        {#if item.sizeBytes !== undefined}
                            <span>{formatSize(item.sizeBytes)}</span>
                        {/if}
                    </div>
                    <ChevronRight size={16} class="chev" />
                </a>
            {/each}
        </div>

        {#if hasMore}
            <div class="more">
                <button
                    type="button"
                    class="btn btn-secondary"
                    disabled={loading}
                    onclick={loadMore}
                >
                    {loading ? 'Loading…' : 'Load more'}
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
        transition: opacity 0.15s;

        &.stale {
            opacity: 0.6;
        }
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
