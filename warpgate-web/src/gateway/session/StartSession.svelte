<script lang="ts">
    // `/web-ssh/start/:targetId`, `/web-db/start/:targetId`: start a new
    // session on the target and show it
    import { ArrowLeft, LoaderCircle } from '@lucide/svelte'
    import { stringifyError } from 'common/errors'
    import { handleReauthError } from 'common/reauth'
    import { onMount } from 'svelte'
    import { push, replace } from 'svelte-spa-router'
    import { createSession, sessionRoute } from '../lib/workspaceSessions'

    interface Props {
        params: { targetId: string }
    }
    const { params }: Props = $props()

    let error = $state<string | null>(null)

    onMount(async () => {
        try {
            const session = await createSession({ id: params.targetId })
            // a database the link asked for (`?database=`)
            const database = new URLSearchParams(
                location.hash.split('?')[1] ?? '',
            ).get('database')
            replace(
                sessionRoute(session.id, database ? { database } : undefined),
            )
        } catch (e) {
            if (await handleReauthError(e)) {
                return
            }
            error = await stringifyError(e)
        }
    })
</script>

<div class="start">
    {#if error}
        <p class="error">{error}</p>
        <button
            type="button"
            class="btn btn-secondary"
            onclick={() => push('/')}
        >
            <ArrowLeft size={16} />
            Back to targets
        </button>
    {:else}
        <p><LoaderCircle size={16} class="spin" /> Starting a session…</p>
    {/if}
</div>

<style lang="scss">
    .start {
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

    .start :global(.spin) {
        animation: spin 0.9s linear infinite;
        vertical-align: -3px;
    }

    @keyframes spin {
        to {
            transform: rotate(360deg);
        }
    }
</style>
