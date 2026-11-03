<script lang="ts">
    import type { LucideIcon } from 'common/ui/kinds'

    // A compact reference to a user/target/role inside log lines and timelines.
    interface Props {
        icon: LucideIcon
        name: string
        href?: string
        tone?: 'user' | 'target' | 'access' | 'admin'
    }

    let { icon: Icon, name, href, tone = 'user' }: Props = $props()
</script>

<svelte:element this={href ? 'a' : 'span'} class="entity-chip {tone}" {href}>
    <Icon size={12} aria-hidden="true" />
    <span class="name">{name}</span>
</svelte:element>

<style lang="scss">
    .entity-chip {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        max-width: 100%;
        padding: 2px 8px;
        border-radius: 6px;
        font: 500 12px / 1.5 var(--wg-mono);
        white-space: nowrap;
        text-decoration: none !important;
        background: var(--wg-surface2);
        color: var(--wg-text);
        vertical-align: middle;

        .name {
            overflow: hidden;
            text-overflow: ellipsis;
        }

        :global(svg) {
            flex: none;
            opacity: 0.8;
        }
    }

    a.entity-chip:hover {
        box-shadow: inset 0 0 0 1px var(--wg-line-strong);
    }

    .user {
        color: var(--wg-accent-strong);
        background: var(--wg-accent-soft);
    }

    .target {
        color: oklch(var(--wg-kind-fg-l) 0.12 250);
        background: oklch(var(--wg-kind-bg-l) var(--wg-kind-bg-c) 250);
    }

    .access {
        color: var(--wg-warn);
        background: var(--wg-warn-soft);
    }

    .admin {
        color: oklch(var(--wg-kind-fg-l) 0.12 295);
        background: oklch(var(--wg-kind-bg-l) var(--wg-kind-bg-c) 295);
    }
</style>
