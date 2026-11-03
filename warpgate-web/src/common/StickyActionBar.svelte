<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        class?: string
        start?: Snippet
        end?: Snippet
        children?: Snippet
    }

    const props: Props = $props()
</script>

<div class="sticky-action-bar {props.class ?? ''}">
    <div class="sticky-action-bar-start">
        {@render props.start?.()}
    </div>
    <div class="sticky-action-bar-content">
        {@render props.children?.()}
    </div>
    {#if props.end}
        <div class="sticky-action-bar-end">
            {@render props.end()}
        </div>
    {/if}
</div>

<style lang="scss">
    .sticky-action-bar {
        position: sticky;
        bottom: 12px;
        z-index: 5;
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px;
        margin-top: 4px;
        padding: 12px 14px;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line-strong);
        border-radius: var(--wg-radius-lg);
        box-shadow: var(--wg-shadow);
    }

    .sticky-action-bar-start,
    .sticky-action-bar-content,
    .sticky-action-bar-end {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px;
        min-width: 0;
    }

    .sticky-action-bar-start {
        flex: 1 1 200px;
    }

    .sticky-action-bar-start:empty {
        flex: 1 1 0;
    }
</style>
