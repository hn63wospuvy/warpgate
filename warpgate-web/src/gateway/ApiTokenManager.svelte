<script lang="ts">
    import {
        FileCode,
        FlaskConical,
        KeyRound,
        Plus,
        TriangleAlert,
    } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import { parseHumantimeDuration } from 'common/duration'
    import { stringifyError } from 'common/errors'
    import { routeQueryParams } from 'common/helpers'
    import Loadable from 'common/Loadable.svelte'
    import { api, type ExistingApiToken } from 'gateway/lib/api'
    import CreateApiTokenModal from './CreateApiTokenModal.svelte'
    import Panel from './profile/Panel.svelte'
    import PanelRow from './profile/PanelRow.svelte'
    import CommandBlock from './targets/CommandBlock.svelte'

    let tokens: ExistingApiToken[] = $state([])
    let creatingToken = $state(false)
    let lastCreatedSecret: string | undefined = $state()
    let error: string | undefined = $state()
    const now = Date.now()

    const urlParams = routeQueryParams()
    const autoCreate = urlParams.get('create') === 'true'
    const paramLabel = urlParams.get('label') ?? ''
    const paramExpiry = urlParams.get('expiry')

    const paramExpirySeconds = paramExpiry
        ? parseHumantimeDuration(paramExpiry)
        : undefined
    const initialExpiryMs =
        paramExpirySeconds !== undefined ? paramExpirySeconds * 1000 : undefined

    if (autoCreate) {
        creatingToken = true
    }

    const tokensPromise = api.getMyApiTokens()

    async function deleteToken(token: ExistingApiToken) {
        tokens = tokens.filter(c => c.id !== token.id)
        await api.deleteMyApiToken(token)
        lastCreatedSecret = undefined
    }

    async function createToken(label: string, expiry: Date) {
        try {
            error = undefined
            const { secret, token } = await api.createApiToken({
                newApiToken: { label, expiry },
            })
            lastCreatedSecret = secret
            tokens = [...tokens, token]
        } catch (err) {
            error = await stringifyError(err)
        }
    }
</script>

<Panel id="api-tokens">
    <PanelRow
        header
        title="API tokens"
        subtitle="Manage Warpgate programmatically. Pass the token in the X-Warpgate-Token header."
    >
        {#snippet actions()}
            <button
                type="button"
                class="btn btn-secondary"
                onclick={() => (creatingToken = true)}
            >
                <Plus size={14} />
                Create token
            </button>
        {/snippet}
        {#if error || lastCreatedSecret}
            <div class="stack">
                {#if error}
                    <Alert color="danger" fade={false}>{error}</Alert>
                {/if}
                {#if lastCreatedSecret}
                    <div class="warning">
                        <TriangleAlert size={16} />
                        Copy the token now. It won't be shown again.
                    </div>
                    <CommandBlock
                        label="Your new token"
                        value={lastCreatedSecret}
                    />
                {/if}
            </div>
        {/if}
    </PanelRow>

    <Loadable promise={tokensPromise} bind:value={tokens}>
        {#snippet children(list)}
            {#if list.length === 0}
                <div class="empty">No tokens yet</div>
            {/if}
            {#each list as token (token.id)}
                {@const expired = token.expiry.getTime() < now}
                <PanelRow
                    icon={KeyRound}
                    title={token.label}
                    subtitle={`${expired ? 'Expired' : 'Expires'} ${token.expiry.toLocaleDateString()}`}
                    pill={expired
                        ? { label: 'Expired', tone: 'danger' }
                        : undefined}
                >
                    {#snippet actions()}
                        <button
                            type="button"
                            class="btn btn-danger btn-sm"
                            onclick={() => deleteToken(token)}
                        >
                            Delete
                        </button>
                    {/snippet}
                </PanelRow>
            {/each}
        {/snippet}
    </Loadable>

    <div class="docs">
        <div class="docs-group">
            <span class="docs-label">User API</span>
            <a target="_blank" href="/@warpgate/api/playground">
                <FlaskConical size={14} />
                Playground
            </a>
            <a target="_blank" href="/@warpgate/api/openapi.json">
                <FileCode size={14} />
                Schema
            </a>
        </div>
        <div class="docs-group">
            <span class="docs-label">Admin API</span>
            <a target="_blank" href="/@warpgate/admin/api/playground">
                <FlaskConical size={14} />
                Playground
            </a>
            <a target="_blank" href="/@warpgate/admin/api/openapi.json">
                <FileCode size={14} />
                Schema
            </a>
        </div>
    </div>
</Panel>

{#if creatingToken}
    <CreateApiTokenModal
        bind:isOpen={creatingToken}
        create={createToken}
        initialLabel={paramLabel}
        {initialExpiryMs}
    />
{/if}

<style lang="scss">
    .stack {
        display: flex;
        flex-direction: column;
        gap: 12px;

        :global(.alert) {
            margin: 0;
        }
    }

    .warning {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 12px;
        border-radius: 10px;
        background: var(--wg-warn-soft);
        color: var(--wg-text);
        font-size: 13px;
        line-height: 1.4;

        :global(svg) {
            color: var(--wg-warn);
            flex: none;
        }
    }

    .empty {
        padding: 14px 20px;
        font-size: 13px;
        color: var(--wg-muted);
    }

    .docs {
        display: flex;
        flex-wrap: wrap;
        gap: 10px 28px;
        padding: 14px 20px;
        background: var(--wg-surface2);
        font-size: 13px;
    }

    .docs-group {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 14px;

        a {
            display: inline-flex;
            align-items: center;
            gap: 5px;
        }
    }

    .docs-label {
        font-weight: 600;
        color: var(--wg-muted);
    }
</style>
