<script lang="ts">
    import { ChevronRight } from '@lucide/svelte'
    import { autosave } from 'common/autosave'
    import type { Snippet } from 'svelte'

    interface Props {
        label: string
        persistKey: string
        defaultOpen?: boolean
        children: Snippet
    }

    const { label, persistKey, defaultOpen = false, children }: Props = $props()

    // svelte-ignore state_referenced_locally -- both are fixed at mount
    const [open] = autosave(persistKey, defaultOpen)
</script>

<button
    type="button"
    class="collapsible-toggle"
    class:open={$open}
    aria-expanded={$open}
    onclick={e => {
        e.preventDefault()
        open.set(!$open)
    }}
>
    <span class="chevron" aria-hidden="true"><ChevronRight size={15} /></span>
    <span>{label}</span>
</button>
{#if $open}
    {@render children()}
{/if}

<style lang="scss">
    .collapsible-toggle {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        padding: 0;
        border: 0;
        background: none;
        color: var(--wg-muted);
        font: 500 13px var(--wg-sans);
        text-align: left;
        cursor: pointer;

        &:hover {
            color: var(--wg-text);
        }

        &:focus-visible {
            outline: none;
            border-radius: 6px;
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }
    }

    .chevron {
        display: grid;
        place-items: center;
        transition: transform 0.15s;
    }

    .open .chevron {
        transform: rotate(90deg);
    }
</style>
