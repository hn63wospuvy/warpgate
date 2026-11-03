<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        /** Draw a hairline border, as used for role chips in list rows */
        outlined?: boolean
        title?: string
        children: Snippet
    }

    const { outlined = true, title, children }: Props = $props()
</script>

<span class="tag" class:outlined {title}>{@render children()}</span>

<style>
    .tag {
        display: inline-block;
        font: 500 12px var(--wg-mono);
        padding: 3px 8px;
        border-radius: 6px;
        background: var(--wg-surface2);
        color: var(--wg-text);
        white-space: nowrap;
        max-width: 100%;
        overflow: hidden;
        text-overflow: ellipsis;
        border: 1px solid transparent;
    }

    .outlined {
        border-color: var(--wg-line);
    }
</style>
