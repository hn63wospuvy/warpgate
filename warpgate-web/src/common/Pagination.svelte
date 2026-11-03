<script lang="ts">
    import { ChevronLeft, ChevronRight } from '@lucide/svelte'

    interface Props {
        page?: number
        pageSize?: number
        total?: number
    }

    let { page = $bindable(0), pageSize = 1, total = 1 }: Props = $props()

    let pages: (number | null)[] = $derived.by(() => {
        let i = 0
        let result = []
        let totalPages = Math.floor((total - 1) / pageSize + 1)
        while (i < totalPages) {
            if (i < 2 || i > totalPages - 3 || Math.abs(i - page) < 3) {
                result.push(i)
            } else if (result[result.length - 1]) {
                result.push(null)
            }
            i++
        }
        return result
    })

    const isLast = $derived((page + 1) * pageSize >= total)
</script>

<nav class="wg-pagination" aria-label="Pagination">
    <button
        type="button"
        class="page"
        disabled={page === 0}
        aria-label="Previous page"
        onclick={() => (page = page - 1)}
    >
        <ChevronLeft size={16} />
    </button>
    {#each pages as i, index (i ?? `gap-${index}`)}
        {#if i !== null}
            <button
                type="button"
                class="page"
                class:active={page === i}
                aria-current={page === i ? 'page' : undefined}
                onclick={() => (page = i)}
            >
                {i + 1}
            </button>
        {:else}
            <span class="gap" aria-hidden="true">…</span>
        {/if}
    {/each}
    <button
        type="button"
        class="page"
        disabled={isLast}
        aria-label="Next page"
        onclick={() => (page = page + 1)}
    >
        <ChevronRight size={16} />
    </button>
</nav>

<style lang="scss">
    .wg-pagination {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 4px;
        margin: 4px 0 16px;
    }

    .page {
        min-width: 34px;
        height: 34px;
        padding: 0 10px;
        display: inline-grid;
        place-items: center;
        border-radius: var(--wg-radius-sm);
        border: 1px solid transparent;
        background: transparent;
        color: var(--wg-muted);
        font: 500 13px var(--wg-mono);
        cursor: pointer;

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }

        &.active {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
            border-color: var(--wg-accent);
        }

        &:disabled {
            opacity: 0.4;
            cursor: default;
        }
    }

    .gap {
        padding: 0 4px;
        color: var(--wg-muted);
    }
</style>
