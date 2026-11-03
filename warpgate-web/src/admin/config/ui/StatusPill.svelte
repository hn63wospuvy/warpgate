<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        tone?: 'ok' | 'muted' | 'warn' | 'danger' | 'accent'
        title?: string
        children: Snippet
    }

    const { tone = 'muted', title, children }: Props = $props()
</script>

<span class="status-pill {tone}" {title}>{@render children()}</span>

<style lang="scss">
    .status-pill {
        font: 600 11px var(--wg-sans);
        padding: 3px 9px;
        border-radius: 99px;
        flex: none;
        white-space: nowrap;
        color: var(--wg-muted);
        background: var(--wg-surface2);

        &.ok {
            color: var(--wg-ok);
            background: color-mix(in oklch, var(--wg-ok) 14%, transparent);
        }

        &.warn {
            color: var(--wg-warn);
            background: var(--wg-warn-soft);
        }

        &.danger {
            color: var(--wg-danger);
            background: var(--wg-danger-soft);
        }

        &.accent {
            color: var(--wg-accent-strong);
            background: var(--wg-accent-soft);
        }
    }
</style>
