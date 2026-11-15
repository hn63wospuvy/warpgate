<script lang="ts">
    import { Eye, Power, Users } from '@lucide/svelte'
    import {
        Button,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import { stringifyError } from 'common/errors'
    import {
        api,
        type WorkspaceSessionInfo,
        WorkspaceSessionKind,
        WorkspaceShareMode,
    } from './lib/api'
    import { rememberPersistent } from './lib/workspaceSessions'

    interface Props {
        session: WorkspaceSessionInfo
        isOpen: boolean
        onClose: () => void
        onUpdated: (session: WorkspaceSessionInfo) => void
        /** The owner ended the session */
        onEnded: () => void
        /** Opened to end the session: ask for confirmation right away */
        confirmEndInitially?: boolean
    }

    const {
        session,
        isOpen,
        onClose,
        onUpdated,
        onEnded,
        confirmEndInitially = false,
    }: Props = $props()

    let name = $state('')
    let persistent = $state(true)
    let shared = $state(false)
    let shareMode = $state<WorkspaceShareMode>(WorkspaceShareMode.View)
    let saving = $state(false)
    let error = $state<string | null>(null)
    let confirmEnd = $state(false)

    const ssh = $derived(session.kind === WorkspaceSessionKind.Ssh)

    $effect(() => {
        if (isOpen) {
            name = session.name
            persistent = session.persistent
            shared = session.shared
            shareMode = session.shareMode
            error = null
            confirmEnd = confirmEndInitially
        }
    })

    async function save() {
        saving = true
        error = null
        try {
            const updated = await api.updateWorkspaceSession({
                id: session.id,
                updateWorkspaceSessionBody: {
                    name: name.trim() || undefined,
                    persistent,
                    shared,
                    shareMode,
                },
            })
            if (ssh && updated.persistent !== session.persistent) {
                rememberPersistent(updated.persistent)
            }
            onUpdated(updated)
            onClose()
        } catch (e) {
            error = await stringifyError(e)
        } finally {
            saving = false
        }
    }

    async function end() {
        saving = true
        error = null
        try {
            await api.deleteWorkspaceSession({ id: session.id })
            onEnded()
        } catch (e) {
            error = await stringifyError(e)
        } finally {
            saving = false
        }
    }
</script>

<Modal {isOpen} toggle={onClose}>
    <ModalHeader toggle={onClose}>Session</ModalHeader>
    <ModalBody>
        {#if session.isOwner}
            <label class="form-label" for="session-name">Name</label>
            <input
                id="session-name"
                class="form-control mb-3"
                maxlength="120"
                bind:value={name}
            >

            {#if ssh}
                <div class="form-check form-switch mb-3">
                    <input
                        id="session-persistent"
                        class="form-check-input"
                        type="checkbox"
                        role="switch"
                        aria-checked={persistent}
                        bind:checked={persistent}
                    >
                    <label class="form-check-label" for="session-persistent">
                        Keep running in the background
                    </label>
                    <div class="hint">
                        {persistent
                            ? 'Shells keep running when you close the page or lose the connection, until you end the session.'
                            : 'The session ends a while after you close the page.'}
                    </div>
                </div>
            {/if}

            <div class="form-check form-switch mb-2">
                <input
                    id="session-shared"
                    class="form-check-input"
                    type="checkbox"
                    role="switch"
                    aria-checked={shared}
                    bind:checked={shared}
                >
                <label class="form-check-label" for="session-shared">
                    Share with everyone who can access {session.targetName}
                </label>
                <div class="hint">
                    They find it on their home page and connect with their own
                    access.
                    {ssh
                        ? 'Everyone sees the same shells.'
                        : 'Everyone sees the same queries; results are not shared.'}
                </div>
            </div>
            {#if shared}
                <div class="modes">
                    <label class:active={shareMode === WorkspaceShareMode.View}>
                        <input
                            type="radio"
                            name="share-mode"
                            value={WorkspaceShareMode.View}
                            bind:group={shareMode}
                        >
                        <Eye size={15} />
                        <span>
                            <strong>View only</strong>
                            <small
                                >{ssh
                                    ? 'Watch the shells'
                                    : 'See the queries'}</small
                            >
                        </span>
                    </label>
                    <label
                        class:active={shareMode === WorkspaceShareMode.Control}
                    >
                        <input
                            type="radio"
                            name="share-mode"
                            value={WorkspaceShareMode.Control}
                            bind:group={shareMode}
                        >
                        <Users size={15} />
                        <span>
                            <strong>Can control</strong>
                            <small
                                >{ssh
                                    ? 'Type, open and close shells'
                                    : 'Edit and run queries'}</small
                            >
                        </span>
                    </label>
                </div>
            {/if}
        {:else}
            <p class="mb-1"><strong>{session.name}</strong></p>
            <p class="text-muted mb-0">
                Shared by {session.ownerUsername} ·
                {session.canControl ? 'you can control it' : 'view only'}
            </p>
        {/if}

        {#if error}
            <div class="alert alert-danger mt-3 mb-0">{error}</div>
        {/if}
    </ModalBody>
    <ModalFooter>
        {#if session.isOwner}
            {#if confirmEnd}
                <span class="me-auto end-confirm">
                    {ssh
                        ? 'End it for everyone? Its shells and running programs exit.'
                        : 'End it for everyone?'}
                </span>
                <Button color="secondary" onclick={() => (confirmEnd = false)}>
                    Keep
                </Button>
                <Button color="danger" disabled={saving} onclick={end}>
                    End session
                </Button>
            {:else}
                <Button
                    color="link"
                    class="me-auto text-danger end-btn"
                    onclick={() => (confirmEnd = true)}
                >
                    <Power size={14} />
                    End session
                </Button>
                <Button color="secondary" onclick={onClose}>Cancel</Button>
                <Button color="primary" disabled={saving} onclick={save}>
                    Save
                </Button>
            {/if}
        {:else}
            <Button color="secondary" onclick={onClose}>Close</Button>
        {/if}
    </ModalFooter>
</Modal>

<style lang="scss">
    .hint {
        font-size: 12.5px;
        color: var(--wg-muted);
        margin-top: 2px;
    }

    .modes {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: 8px;
        margin: 8px 0 0 2.5em;

        label {
            display: flex;
            align-items: flex-start;
            gap: 8px;
            padding: 10px;
            border-radius: 10px;
            border: 1px solid var(--wg-line-strong);
            cursor: pointer;

            &.active {
                border-color: var(--wg-accent);
                background: var(--wg-accent-soft);
            }

            input {
                display: none;
            }

            :global(svg) {
                margin-top: 2px;
                flex: none;
            }

            span {
                display: flex;
                flex-direction: column;
                line-height: 1.3;
            }

            small {
                color: var(--wg-muted);
            }
        }
    }

    .end-confirm {
        font-size: 13px;
    }

    :global(.end-btn) {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        padding-left: 0;
        text-decoration: none;
    }
</style>
