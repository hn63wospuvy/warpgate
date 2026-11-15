<script lang="ts">
    import { Table2, Terminal, Trash2, Users } from '@lucide/svelte'
    import { stringifyError } from 'common/errors'
    import { showToast } from 'common/ui/toast'
    import {
        api,
        type WorkspaceSessionInfo,
        WorkspaceSessionKind,
    } from '../lib/api'
    import { openSession, relativeTime } from '../lib/workspaceSessions'

    interface Props {
        sessions: WorkspaceSessionInfo[]
        /** Show the target's name on each row */
        showTarget?: boolean
        onEnded?: (session: WorkspaceSessionInfo) => void
        onOpen?: (session: WorkspaceSessionInfo) => void
    }

    const { sessions, showTarget = true, onEnded, onOpen }: Props = $props()

    async function end(session: WorkspaceSessionInfo) {
        const what =
            session.kind === WorkspaceSessionKind.Ssh
                ? 'Its shells and running programs exit'
                : 'Its saved queries are discarded'
        if (
            !confirm(`End “${session.name}” on ${session.targetName}? ${what}.`)
        ) {
            return
        }
        try {
            await api.deleteWorkspaceSession({ id: session.id })
            onEnded?.(session)
            showToast('Session ended')
        } catch (e) {
            showToast(await stringifyError(e))
        }
    }

    function open(session: WorkspaceSessionInfo) {
        onOpen?.(session)
        openSession(session)
    }
</script>

<ul class="sessions">
    {#each sessions as s (s.id)}
        <li>
            <button type="button" class="row-main" onclick={() => open(s)}>
                <span
                    class="icon"
                    class:db={s.kind === WorkspaceSessionKind.Db}
                >
                    {#if s.kind === WorkspaceSessionKind.Ssh}
                        <Terminal size={15} />
                    {:else}
                        <Table2 size={15} />
                    {/if}
                </span>
                <span class="text">
                    <span class="name">
                        {s.name}
                        {#if s.live}
                            <span class="live" title="Open right now"></span>
                        {/if}
                    </span>
                    <span class="meta">
                        {#if showTarget}
                            {s.targetName}
                            ·
                        {/if}
                        {#if !s.isOwner}
                            <Users size={11} />
                            {s.ownerUsername}
                            ·
                            {s.canControl ? 'can control' : 'view only'}
                            ·
                        {:else if s.shared}
                            <Users size={11} />
                            shared ·
                        {/if}
                        {relativeTime(s.lastUsed)}
                    </span>
                </span>
            </button>
            {#if s.isOwner}
                <button
                    type="button"
                    class="end"
                    title="End this session"
                    aria-label="End {s.name}"
                    onclick={() => end(s)}
                >
                    <Trash2 size={14} />
                </button>
            {/if}
        </li>
    {/each}
</ul>

<style lang="scss">
    .sessions {
        list-style: none;
        margin: 0;
        padding: 0;
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
        gap: 8px;
    }

    li {
        display: flex;
        align-items: center;
        min-width: 0;
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg, 12px);
        background: var(--wg-surface);

        &:hover {
            border-color: var(--wg-line-strong);
        }
    }

    .row-main {
        flex: 1;
        min-width: 0;
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 10px 12px;
        border: 0;
        background: none;
        color: var(--wg-text);
        text-align: left;
        cursor: pointer;
    }

    .icon {
        flex: none;
        width: 30px;
        height: 30px;
        display: grid;
        place-items: center;
        border-radius: 8px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);

        &.db {
            background: oklch(var(--wg-kind-bg-l, 0.95) 0.04 295);
            color: oklch(var(--wg-kind-fg-l, 0.45) 0.12 295);
        }
    }

    .text {
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 2px;
    }

    .name {
        display: flex;
        align-items: center;
        gap: 6px;
        font: 600 14px var(--wg-sans);
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .live {
        flex: none;
        width: 7px;
        height: 7px;
        border-radius: 99px;
        background: var(--wg-success, #3fb37f);
    }

    .meta {
        display: flex;
        align-items: center;
        gap: 4px;
        font-size: 12px;
        color: var(--wg-muted);
        overflow: hidden;
        white-space: nowrap;
        text-overflow: ellipsis;
    }

    .end {
        flex: none;
        width: 34px;
        height: 34px;
        margin-right: 6px;
        display: grid;
        place-items: center;
        border: 0;
        border-radius: 8px;
        background: none;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
            color: var(--wg-danger);
        }
    }
</style>
