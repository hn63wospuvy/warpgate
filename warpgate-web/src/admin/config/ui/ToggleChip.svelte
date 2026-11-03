<script lang="ts">
    import { Check, Plus } from '@lucide/svelte'
    import type { Snippet } from 'svelte'

    interface Props {
        active: boolean
        disabled?: boolean
        title?: string
        /** Visually de-emphasised, e.g. an expired role assignment */
        dimmed?: boolean
        onclick?: (e: MouseEvent) => void
        children: Snippet
    }

    const {
        active,
        disabled = false,
        title,
        dimmed = false,
        onclick,
        children,
    }: Props = $props()
</script>

<button
    type="button"
    class="toggle-chip"
    class:active
    class:dimmed
    aria-pressed={active}
    {disabled}
    {title}
    {onclick}
>
    {#if active}
        <Check size={14} />
    {:else}
        <Plus size={14} />
    {/if}
    <span>{@render children()}</span>
</button>

<style lang="scss">
    .toggle-chip {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        min-height: 34px;
        padding: 0 12px;
        border-radius: 999px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 500 13px var(--wg-sans);
        cursor: pointer;
        max-width: 100%;
        transition:
            background-color 0.15s,
            border-color 0.15s,
            color 0.15s;

        span {
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }

        :global(svg) {
            flex: none;
        }

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
        }

        &.active {
            border-color: var(--wg-accent);
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        &.dimmed {
            opacity: 0.6;

            span {
                text-decoration: line-through;
            }
        }

        &:disabled {
            cursor: not-allowed;
            opacity: 0.55;
        }

        &:focus-visible {
            outline: none;
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }
    }
</style>
