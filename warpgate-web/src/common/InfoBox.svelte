<script lang="ts">
    import type { IconDefinition } from '@fortawesome/free-solid-svg-icons'
    import { Info, TriangleAlert } from '@lucide/svelte'
    import type { LucideIcon } from 'common/ui/kinds'
    import type { Snippet } from 'svelte'
    import Fa from 'svelte-fa'

    interface Props {
        class?: string
        children: Snippet
        variant?: 'info' | 'warning'
        /** A lucide icon component (FontAwesome definitions still work for older callers) */
        icon?: LucideIcon | IconDefinition
    }

    let {
        children,
        class: className = 'mt-3 mb-4',
        variant = 'info',
        icon,
    }: Props = $props()

    function isFaIcon(i: unknown): i is IconDefinition {
        return typeof i === 'object' && i !== null && 'icon' in i
    }

    const LucideComponent = $derived(
        icon && !isFaIcon(icon)
            ? icon
            : variant === 'warning'
              ? TriangleAlert
              : Info,
    )
</script>

<div class="info-box {variant} {className}">
    <span class="icon" aria-hidden="true">
        {#if isFaIcon(icon)}
            <Fa {icon} />
        {:else}
            <LucideComponent size={16} />
        {/if}
    </span>
    <div class="text">{@render children()}</div>
</div>

<style lang="scss">
    .info-box {
        display: flex;
        align-items: flex-start;
        gap: 8px;
        padding: 10px 12px;
        border-radius: var(--wg-radius);
        background: var(--wg-surface2);
        color: var(--wg-text);
        font-size: 13px;
        line-height: 1.45;

        .icon {
            display: grid;
            place-items: center;
            flex: none;
            height: 19px;
            color: var(--wg-muted);
        }

        &.warning {
            background: var(--wg-warn-soft);

            .icon {
                color: var(--wg-warn);
            }
        }
    }

    .text {
        min-width: 0;
        flex: 1;
    }
</style>
