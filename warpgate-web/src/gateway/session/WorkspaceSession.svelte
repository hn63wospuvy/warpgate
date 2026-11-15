<script lang="ts">
    // `/session/:workspaceId`: a saved session, shown by the client for its kind
    import { ArrowLeft, LoaderCircle } from '@lucide/svelte'
    import { stringifyError } from 'common/errors'
    import { handleReauthError } from 'common/reauth'
    import { onMount } from 'svelte'
    import { push } from 'svelte-spa-router'
    import {
        api,
        ResponseError,
        type WorkspaceSessionInfo,
        WorkspaceSessionKind,
    } from '../lib/api'
    import WebDb from '../WebDb.svelte'
    import WebSsh from '../WebSsh.svelte'

    interface Props {
        params: { workspaceId: string }
    }
    const { params }: Props = $props()

    let session = $state<WorkspaceSessionInfo | null>(null)
    let error = $state<string | null>(null)
    let notFound = $state(false)

    onMount(async () => {
        try {
            session = await api.getWorkspaceSession({ id: params.workspaceId })
        } catch (e) {
            if (await handleReauthError(e)) {
                return
            }
            if (e instanceof ResponseError && e.response.status === 404) {
                notFound = true
                return
            }
            error = await stringifyError(e)
        }
    })
</script>

{#if session?.kind === WorkspaceSessionKind.Ssh}
    <WebSsh params={{}} workspace={session} />
{:else if session?.kind === WorkspaceSessionKind.Db}
    <WebDb params={{}} workspace={session} />
{:else}
    <div class="state">
        {#if notFound}
            <p>This session has ended, or it isn't shared with you.</p>
        {:else if error}
            <p class="error">{error}</p>
        {:else}
            <p><LoaderCircle size={16} class="spin" /> Loading…</p>
        {/if}
        {#if notFound || error}
            <button
                type="button"
                class="btn btn-secondary"
                onclick={() => push('/')}
            >
                <ArrowLeft size={16} />
                Back to targets
            </button>
        {/if}
    </div>
{/if}

<style lang="scss">
    .state {
        position: fixed;
        inset: 0;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 12px;
        background: var(--wg-bg);
        color: var(--wg-muted);
    }

    .error {
        color: var(--wg-danger);
        max-width: 480px;
        text-align: center;
    }

    .state :global(.spin) {
        animation: spin 0.9s linear infinite;
        vertical-align: -3px;
    }

    @keyframes spin {
        to {
            transform: rotate(360deg);
        }
    }
</style>
