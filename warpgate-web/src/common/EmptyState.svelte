<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        title: string
        hint?: string
        /** Optional call to action below the hint */
        children?: Snippet
    }

    const { title, hint = '', children }: Props = $props()
</script>

<div class="empty-state">
    <h2>{title}</h2>
    {#if hint}
        <p>{hint}</p>
    {/if}
    {#if children}
        <div class="actions">{@render children()}</div>
    {/if}
</div>

<style lang="scss">
    .empty-state {
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 6px;
        text-align: center;
        padding: 48px 16px;
        margin: 8px 0 24px;
        border: 1px dashed var(--wg-line-strong);
        border-radius: var(--wg-radius-lg);
    }

    h2 {
        margin: 0;
        font: 600 16px / 1.3 var(--wg-sans);
        color: var(--wg-text);
    }

    p {
        margin: 0;
        max-width: 420px;
        font-size: 14px;
        line-height: 1.5;
        color: var(--wg-muted);
        text-wrap: pretty;
    }

    .actions {
        margin-top: 12px;
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
        justify-content: center;
    }
</style>
