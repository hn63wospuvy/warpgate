<script lang="ts">
    import { autosave } from 'common/autosave'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import LogViewer from './log-viewer/LogViewer.svelte'

    interface Props {
        params?: {
            id?: string
        }
        filterKind?: FilterKind
    }

    let { params, filterKind = undefined }: Props = $props()

    let [target] = autosave<'all' | 'audit'>('log.target', 'all')

    type FilterKind = 'user' | 'access-role' | 'admin-role'

    const CHIPS: { value: 'all' | 'audit'; label: string }[] = [
        { value: 'all', label: 'All events' },
        { value: 'audit', label: 'Audit only' },
    ]

    let filters = $derived({
        target: filterKind
            ? 'audit'
            : $target === 'audit'
              ? 'audit'
              : undefined,
        relatedUsers: filterKind === 'user' ? params?.id : undefined,
        relatedAccessRoles:
            filterKind === 'access-role' ? params?.id : undefined,
        relatedAdminRoles: filterKind === 'admin-role' ? params?.id : undefined,
    })

    const title = $derived(
        filterKind === 'user'
            ? 'User audit log'
            : filterKind === 'access-role'
              ? 'Access role audit log'
              : filterKind === 'admin-role'
                ? 'Admin role audit log'
                : 'Logs',
    )
</script>

<div class="log-page">
    <PageHeader
        {title}
        subtitle={filterKind
            ? undefined
            : 'Authentication, connection and configuration events.'}
    >
        {#if filterKind && params?.id}
            <p class="subject">
                {filterKind === 'user' ? 'User ID' : 'Role ID'}
                <code>{params.id}</code>
            </p>
        {/if}
    </PageHeader>

    {#key `${$target}-${filterKind}-${params?.id}`}
        <LogViewer {filters}>
            {#snippet toolbar()}
                {#if !filterKind}
                    <fieldset class="chips" aria-label="Event type">
                        {#each CHIPS as chip (chip.value)}
                            <button
                                type="button"
                                class="chip"
                                class:active={$target === chip.value}
                                aria-pressed={$target === chip.value}
                                onclick={() => ($target = chip.value)}
                            >
                                {chip.label}
                            </button>
                        {/each}
                    </fieldset>
                {/if}
            {/snippet}
        </LogViewer>
    {/key}
</div>

<style lang="scss">
    .log-page {
        display: flex;
        flex-direction: column;
        height: 100%;
        min-height: 0;
    }

    .subject {
        margin: 0;
        color: var(--wg-muted);
        font-size: 14px;
    }

    .chips {
        border: 0;
        margin: 0;
        min-width: 0;
        display: flex;
        flex-wrap: wrap;
        gap: 6px;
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
    }
</style>
