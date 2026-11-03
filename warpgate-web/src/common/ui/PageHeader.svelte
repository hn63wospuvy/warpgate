<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        title: string
        subtitle?: string
        /** Rendered above the title, e.g. a back link */
        back?: Snippet
        actions?: Snippet
        children?: Snippet
    }

    const { title, subtitle, back, actions, children }: Props = $props()
</script>

{#if back}
    <div class="back">{@render back()}</div>
{/if}
<div class="page-header">
    <div class="text">
        <h1>{title}</h1>
        {#if subtitle}
            <p>{subtitle}</p>
        {/if}
        {@render children?.()}
    </div>
    {#if actions}
        <div class="actions">{@render actions()}</div>
    {/if}
</div>

<style>
    .back {
        margin-bottom: 0.75rem;
    }

    .back :global(a),
    .back :global(button) {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        background: none;
        border: 0;
        padding: 0;
        color: var(--wg-muted);
        font: 500 14px var(--wg-sans);
        text-decoration: none;
        cursor: pointer;
    }

    .page-header {
        display: flex;
        flex-wrap: wrap;
        gap: 12px;
        align-items: flex-end;
        margin-bottom: 1.5rem;
    }

    .text {
        flex: 1 1 280px;
        display: flex;
        flex-direction: column;
        gap: 6px;
        min-width: 0;
    }

    h1 {
        margin: 0;
        font: 600 28px / 1.15 var(--wg-sans);
        letter-spacing: -0.02em;
        overflow-wrap: anywhere;
    }

    p {
        margin: 0;
        color: var(--wg-muted);
        font-size: 15px;
    }

    .actions {
        display: flex;
        gap: 8px;
        flex-wrap: wrap;
    }
</style>
