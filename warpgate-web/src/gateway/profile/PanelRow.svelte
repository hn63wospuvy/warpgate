<script lang="ts">
    import type { LucideIcon } from 'common/ui/kinds'
    import type { Snippet } from 'svelte'

    interface Props {
        icon?: LucideIcon
        title: string
        subtitle?: string
        /** Render the subtitle in the mono face (keys, fingerprints, ids) */
        monoSubtitle?: boolean
        /** A section header row: bigger padding, no icon column */
        header?: boolean
        /** Small status pill after the title */
        pill?: { label: string; tone?: 'on' | 'off' | 'warn' | 'danger' }
        /** Extra inline content after the subtitle, e.g. badges */
        meta?: Snippet
        actions?: Snippet
        /** Expanded content below the row, e.g. an inline form */
        children?: Snippet
    }

    const {
        icon: Icon,
        title,
        subtitle,
        monoSubtitle = false,
        header = false,
        pill,
        meta,
        actions,
        children,
    }: Props = $props()
</script>

<div class="row-wrap">
    <div class="panel-row" class:header class:item={!header}>
        {#if Icon}
            <span class="icon"><Icon size={header ? 20 : 18} /></span>
        {/if}
        <div class="text">
            <div class="title">
                {title}
                {#if pill}
                    <span class="pill {pill.tone ?? 'on'}">{pill.label}</span>
                {/if}
            </div>
            {#if subtitle}
                <div class="subtitle" class:mono={monoSubtitle}>
                    {subtitle}
                </div>
            {/if}
            {#if meta}
                <div class="meta">{@render meta()}</div>
            {/if}
        </div>
        {#if actions}
            <div class="actions">{@render actions()}</div>
        {/if}
    </div>
    {#if children}
        <div class="expanded">{@render children()}</div>
    {/if}
</div>

<style lang="scss">
    .panel-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;

        &.header {
            padding: 18px 20px;
            gap: 12px 16px;
        }

        &.item {
            padding: 14px 20px;
        }
    }

    .icon {
        display: grid;
        color: var(--wg-muted);
        flex: none;
    }

    .text {
        flex: 1 1 220px;
        min-width: 0;
    }

    .title {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 8px;
        font: 600 14px var(--wg-sans);
        overflow-wrap: anywhere;

        .header & {
            font-size: 15px;
        }
    }

    .subtitle {
        font-size: 13px;
        color: var(--wg-muted);
        overflow: hidden;
        text-overflow: ellipsis;

        &.mono {
            font: 400 12px var(--wg-mono);
            white-space: nowrap;
        }
    }

    .meta {
        display: flex;
        flex-wrap: wrap;
        gap: 6px;
        margin-top: 4px;
    }

    .pill {
        font: 600 11px var(--wg-sans);
        padding: 2px 8px;
        border-radius: 99px;

        &.on {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        &.off {
            background: var(--wg-surface2);
            color: var(--wg-muted);
        }

        &.warn {
            background: var(--wg-warn-soft);
            color: var(--wg-warn);
        }

        &.danger {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }

    .actions {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
        align-items: center;
    }

    .expanded {
        padding: 0 20px 18px;
    }
</style>
