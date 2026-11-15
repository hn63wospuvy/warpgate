<script lang="ts">
    import {
        ArrowLeft,
        Database,
        LoaderCircle,
        Share2,
        Users,
    } from '@lucide/svelte'
    import DbConsole from 'common/db/DbConsole.svelte'
    import { createRemoteAdapter } from 'common/db/remoteAdapter'
    import type {
        DbAdapter,
        DbConsolePersistence,
        DbSavedState,
    } from 'common/db/types'
    import {
        createWebDbSession,
        getWebDbSession,
        WebDbApiError,
    } from 'common/db/webDbApi'
    import { stringifyError } from 'common/errors'
    import { handleReauthError } from 'common/reauth'
    import { showToast } from 'common/ui/toast'
    import { onDestroy, onMount } from 'svelte'
    import { push } from 'svelte-spa-router'
    import {
        api,
        ResponseError,
        TargetKind,
        type WorkspaceSessionInfo,
    } from './lib/api'
    import SessionSettings from './SessionSettings.svelte'

    // Matches both routes (start & reattach), or a workspace session
    interface Props {
        params: { sessionId?: string; targetId?: string }
        /** The saved session shown here: its queries are kept (and shared) */
        workspace?: WorkspaceSessionInfo
    }
    const { params, workspace }: Props = $props()

    // svelte-ignore state_referenced_locally
    let wsInfo = $state<WorkspaceSessionInfo | null>(workspace ?? null)
    let persistence = $state<DbConsolePersistence | null>(null)
    let settingsOpen = $state(false)

    /** How often a shared session looks for queries saved by others */
    const POLL_MS = 4000
    const SAVE_DELAY_MS = 800

    function makePersistence(
        info: WorkspaceSessionInfo,
        initial: DbSavedState | null,
        initialVersion: number,
    ): DbConsolePersistence {
        let version = initialVersion
        let pending: DbSavedState | null = null
        let timer: ReturnType<typeof setTimeout> | undefined
        let saving: Promise<void> = Promise.resolve()

        function flush() {
            const state = pending
            pending = null
            if (!state) {
                return
            }
            saving = saving.then(async () => {
                try {
                    const saved = await api.saveWorkspaceSessionState({
                        id: info.id,
                        saveWorkspaceSessionStateBody: { state },
                    })
                    version = saved.version
                } catch {
                    // ended, unshared or offline: the next change tries again
                }
            })
        }

        window.addEventListener('pagehide', flush)

        return {
            initial,
            readOnly: !info.canControl,
            save(state) {
                pending = state
                clearTimeout(timer)
                timer = setTimeout(flush, SAVE_DELAY_MS)
            },
            watch(onRemote) {
                // only a shared session has anyone else writing to it
                const poll = setInterval(async () => {
                    if (!wsInfo?.shared || pending || document.hidden) {
                        return
                    }
                    try {
                        const remote = await api.getWorkspaceSessionState({
                            id: info.id,
                        })
                        if (remote.version > version) {
                            version = remote.version
                            onRemote((remote.state ?? {}) as DbSavedState)
                        }
                    } catch {
                        // try again on the next tick
                    }
                }, POLL_MS)
                return () => {
                    clearInterval(poll)
                    flush()
                    window.removeEventListener('pagehide', flush)
                }
            },
        }
    }

    let adapter = $state<DbAdapter | null>(null)
    let targetLabel = $state<string | null>(null)
    let error = $state<string | null>(null)
    let notFound = $state(false)
    let cancelled = false

    const originalTitle = document.title

    // The route carries the target's id (like web SSH); the API wants its name.
    async function resolveTargetName(targetId: string): Promise<string> {
        const targets = await api.getTargets({})
        const target =
            targets.find(t => t.id === targetId) ??
            targets.find(t => t.name === targetId)
        if (!target) {
            throw new Error(
                "This target doesn't exist or you don't have access to it.",
            )
        }
        if (
            target.kind !== TargetKind.MySql &&
            target.kind !== TargetKind.Postgres
        ) {
            throw new Error(`${target.name} isn't a database target.`)
        }
        return target.name
    }

    async function openWorkspace(info: WorkspaceSessionInfo) {
        targetLabel = info.targetName
        const saved = await api.getWorkspaceSessionState({ id: info.id })
        const state = (saved.state ?? null) as DbSavedState | null
        const database =
            new URLSearchParams(location.hash.split('?')[1] ?? '').get(
                'database',
            ) ||
            state?.database ||
            undefined
        const connect = (db?: string) =>
            createWebDbSession({ target_name: info.targetName, database: db })
        const session = await connect(database)
        if (cancelled) {
            await createRemoteAdapter(session).close()
            return
        }
        persistence = makePersistence(info, state, saved.version)
        // reopen transparently when the gateway drops an idle connection
        adapter = createRemoteAdapter(session, { reconnect: connect })
    }

    async function open() {
        if (wsInfo) {
            await openWorkspace(wsInfo)
            return
        }
        let sessionId = params.sessionId
        if (!sessionId && params.targetId) {
            const targetName = await resolveTargetName(params.targetId)
            targetLabel = targetName
            const database =
                new URLSearchParams(location.hash.split('?')[1] ?? '').get(
                    'database',
                ) || undefined
            const session = await createWebDbSession({
                target_name: targetName,
                database,
            })
            sessionId = session.id
            if (cancelled) {
                await createRemoteAdapter(session).close()
                return
            }
            history.replaceState(history.state, '', `#/web-db/${session.id}`)
            adapter = createRemoteAdapter(session)
            return
        }
        if (!sessionId) {
            notFound = true
            return
        }
        adapter = createRemoteAdapter(await getWebDbSession(sessionId))
    }

    function backToTargets() {
        if (window.opener) {
            window.close()
        }
        push('/')
    }

    function onClose() {
        const name = adapter?.info.name
        adapter = null
        if (name) {
            showToast(
                wsInfo
                    ? `Disconnected from ${name}. The session keeps your queries.`
                    : `Disconnected from ${name}. Queries were logged.`,
            )
        }
        backToTargets()
    }

    function onEnded() {
        settingsOpen = false
        void adapter?.close()
        adapter = null
        showToast('Session ended')
        push('/')
    }

    $effect(() => {
        const name = adapter?.info.name ?? targetLabel
        document.title = name ? `${name} - ${originalTitle}` : originalTitle
    })

    onMount(async () => {
        try {
            await open()
        } catch (e) {
            // Let the shared re-auth flow see our 401s as the generated client's
            const err =
                e instanceof WebDbApiError && e.status === 401
                    ? new ResponseError(new Response(e.body, { status: 401 }))
                    : e
            if (await handleReauthError(err)) {
                return
            }
            if (e instanceof WebDbApiError && e.status === 404) {
                notFound = true
                return
            }
            error = await stringifyError(e)
        }
    })

    onDestroy(() => {
        cancelled = true
        document.title = originalTitle
    })
</script>

<div class="web-db">
    {#if adapter}
        <DbConsole {adapter} {onClose} persistence={persistence ?? undefined}>
            {#snippet headerExtra()}
                {#if wsInfo}
                    <button
                        type="button"
                        class="session-chip"
                        title="Session settings"
                        onclick={() => (settingsOpen = true)}
                    >
                        {#if wsInfo.shared}
                            <Users size={13} />
                        {:else if wsInfo.isOwner}
                            <Share2 size={13} />
                        {/if}
                        <span>{wsInfo.name}</span>
                        {#if !wsInfo.isOwner}
                            <span class="by">· {wsInfo.ownerUsername}</span>
                        {/if}
                    </button>
                {/if}
            {/snippet}
        </DbConsole>
    {:else}
        <div class="state-page">
            <div class="state-card">
                <div class="state-icon" aria-hidden="true">
                    <Database size={20} />
                </div>
                {#if notFound}
                    <h1>Session not found</h1>
                    <p>It may have expired or been closed.</p>
                {:else if error}
                    <h1>Couldn't open the database</h1>
                    <p class="error-text">{error}</p>
                {:else}
                    <h1>
                        Connecting{targetLabel ? ` to ${targetLabel}` : ''}…
                    </h1>
                    <p>
                        <LoaderCircle size={14} class="spin" />
                        If this target requires approval, the console opens once
                        an administrator approves the session.
                    </p>
                {/if}
                <button
                    type="button"
                    class="btn btn-secondary"
                    onclick={backToTargets}
                >
                    <ArrowLeft size={16} />
                    {notFound || error ? 'Back to targets' : 'Cancel'}
                </button>
            </div>
        </div>
    {/if}
</div>

{#if wsInfo}
    <SessionSettings
        session={wsInfo}
        isOpen={settingsOpen}
        onClose={() => (settingsOpen = false)}
        onUpdated={info => (wsInfo = info)}
        {onEnded}
    />
{/if}

<style lang="scss">
    .session-chip {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        max-width: 240px;
        height: 30px;
        padding: 0 10px;
        border-radius: 99px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 500 12.5px var(--wg-sans);
        cursor: pointer;
        white-space: nowrap;

        span {
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .by {
            color: var(--wg-muted);
        }

        &:hover {
            background: var(--wg-surface2);
        }
    }

    .web-db {
        position: fixed;
        inset: 0;
        background: var(--wg-bg);
        color: var(--wg-text);
    }

    .state-page {
        height: 100%;
        display: grid;
        place-items: center;
        padding: 16px;
    }

    .state-card {
        width: 100%;
        max-width: 440px;
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: 12px;
        padding: 24px;
        border-radius: var(--wg-radius-lg);
        border: 1px solid var(--wg-line);
        background: var(--wg-surface);
        box-shadow: var(--wg-shadow);

        h1 {
            font: 600 18px var(--wg-sans);
            margin: 0;
            word-break: break-word;
        }

        p {
            margin: 0;
            color: var(--wg-muted);
            font-size: 14px;
            line-height: 1.5;

            :global(.spin) {
                vertical-align: -2px;
                margin-right: 4px;
                animation: spin 0.9s linear infinite;
            }
        }

        .error-text {
            color: var(--wg-danger);
            font-family: var(--wg-mono);
            font-size: 13px;
            white-space: pre-wrap;
            word-break: break-word;
        }

        .btn {
            display: inline-flex;
            align-items: center;
            gap: 6px;
            margin-top: 4px;
        }
    }

    .state-icon {
        width: 38px;
        height: 38px;
        border-radius: 10px;
        display: grid;
        place-items: center;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
    }

    @keyframes spin {
        to {
            transform: rotate(360deg);
        }
    }
</style>
