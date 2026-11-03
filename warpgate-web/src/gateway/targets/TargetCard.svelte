<script lang="ts">
    import { timeAgo } from 'admin/lib/time'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import KindIcon from 'common/ui/KindIcon.svelte'
    import { TargetKind, type TargetSnapshot } from 'gateway/lib/api'
    import { openTargetsInNewTab, serverInfo } from 'gateway/lib/store'
    import {
        type PrimaryAction,
        primaryAction,
        targetAddress,
    } from './targetActions'

    interface Props {
        target: TargetSnapshot
        busy?: boolean
        /** Opens the connection sheet */
        open: (target: TargetSnapshot) => void
        /** Runs the card's primary action */
        run: (target: TargetSnapshot, action: PrimaryAction) => void
    }

    const { target, busy = false, open, run }: Props = $props()

    const action = $derived(primaryAction(target, $serverInfo))
    const ActionIcon = $derived(action.icon)

    /** Compact "2h ago" form; the card footer has little room next to the action button */
    function shortAgo(t: Date): string {
        const minutes = Math.floor((Date.now() - t.getTime()) / 60_000)
        if (minutes < 1) {
            return 'just now'
        }
        if (minutes < 60) {
            return `${minutes}m ago`
        }
        const hours = Math.floor(minutes / 60)
        if (hours < 24) {
            return `${hours}h ago`
        }
        const days = Math.floor(hours / 24)
        if (days < 30) {
            return `${days}d ago`
        }
        return t.toLocaleDateString()
    }
</script>

<div class="target-card" class:busy>
    <div class="top">
        <KindIcon kind={target.kind} />
        <div class="title">
            <button
                type="button"
                class="name open"
                title={target.name}
                aria-label={`${target.name}: connection options`}
                onclick={() => open(target)}
            >
                {target.name}
            </button>
            <div class="address">{targetAddress(target, $serverInfo)}</div>
        </div>
        <KindBadge kind={target.kind} />
    </div>
    {#if target.description}
        <div class="description">{target.description}</div>
    {:else}
        <div class="spacer"></div>
    {/if}
    <div class="bottom">
        <span class="status" class:busy>
            {#if busy}
                Connecting…
            {:else if target.lastUsed}
                Last used
                <time
                    datetime={target.lastUsed.toISOString()}
                    title={`${timeAgo(target.lastUsed)} · ${target.lastUsed.toLocaleString()}`}
                >
                    {shortAgo(target.lastUsed)}
                </time>
            {:else}
                Never used
            {/if}
        </span>
        {#if action.href}
            <a
                class="action"
                href={action.href}
                target={action.kind === 'http' && $openTargetsInNewTab
                    ? '_blank'
                    : undefined}
                rel={target.kind === TargetKind.Http ? 'noopener' : undefined}
                onclick={e => {
                    e.stopPropagation()
                    if (e.metaKey || e.ctrlKey || e.shiftKey) {
                        return
                    }
                    e.preventDefault()
                    run(target, action)
                }}
            >
                <ActionIcon size={14} />
                {action.label}
            </a>
        {:else}
            <button
                type="button"
                class="action"
                onclick={e => {
                    e.stopPropagation()
                    run(target, action)
                }}
            >
                <ActionIcon size={14} />
                {action.label}
            </button>
        {/if}
    </div>
</div>

<style lang="scss">
    .target-card {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        padding: 16px;
        display: flex;
        flex-direction: column;
        gap: 12px;
        position: relative;
        cursor: pointer;
        min-width: 0;
        transition:
            border-color 0.15s,
            box-shadow 0.15s;

        &:hover {
            border-color: var(--wg-line-strong);
            box-shadow: var(--wg-shadow);
        }

        &:has(.open:focus-visible) {
            border-color: var(--wg-accent);
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }

        &.busy {
            border-color: var(--wg-accent);
        }
    }

    .top {
        display: flex;
        align-items: center;
        gap: 10px;
    }

    .title {
        flex: 1;
        min-width: 0;
    }

    // The name button's hit area covers the whole card; the action link
    // sits above it so both stay real, separately focusable controls
    .open {
        display: block;
        width: 100%;
        padding: 0;
        border: 0;
        background: none;
        color: inherit;
        text-align: left;
        cursor: pointer;

        &:focus-visible {
            outline: none;
        }

        &::after {
            content: '';
            position: absolute;
            inset: 0;
            border-radius: inherit;
        }
    }

    .name {
        font: 600 15px var(--wg-mono);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .address {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .description {
        font-size: 14px;
        color: var(--wg-muted);
        line-height: 1.4;
        flex: 1;
        overflow-wrap: anywhere;
    }

    .spacer {
        flex: 1;
    }

    .bottom {
        display: flex;
        align-items: center;
        gap: 8px;
    }

    .status {
        flex: 1;
        min-width: 0;
        font-size: 12px;
        color: var(--wg-muted);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;

        &.busy {
            color: var(--wg-accent-strong);
        }
    }

    .action {
        position: relative;
        z-index: 1;
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 32px;
        padding: 0 12px;
        border-radius: 8px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 500 13px var(--wg-sans);
        cursor: pointer;
        text-decoration: none !important;
        transition:
            background-color 0.15s,
            color 0.15s,
            border-color 0.15s;

        &:hover,
        &:focus-visible {
            background: var(--wg-accent);
            color: var(--wg-accent-ink);
            border-color: var(--wg-accent);
            outline: none;
        }
    }
</style>
