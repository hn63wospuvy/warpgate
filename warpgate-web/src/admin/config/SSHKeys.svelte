<script lang="ts">
    import {
        Copy,
        KeyRound,
        Pencil,
        Plus,
        Server,
        Trash2,
        Upload,
    } from '@lucide/svelte'
    import { Alert, Button } from '@sveltestrap/sveltestrap'
    import {
        api,
        type SSHClientKey,
        type SSHClientKeyKind,
        type SSHKnownHost,
    } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import { isSecretRef } from 'common/SecretRefInput.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { showToast } from 'common/ui/toast'
    import copyTextToClipboard from 'copy-text-to-clipboard'
    import ClientKeyModal from './ClientKeyModal.svelte'
    import GenerateClientKeyModal from './GenerateClientKeyModal.svelte'
    import ListSurface from './ui/ListSurface.svelte'
    import StatusPill from './ui/StatusPill.svelte'
    import Tag from './ui/Tag.svelte'

    function copy(text: string, what: string) {
        copyTextToClipboard(text)
        showToast(`${what} copied`)
    }

    let error: string | undefined = $state()
    let knownHosts: SSHKnownHost[] | undefined = $state()
    let clientKeys: SSHClientKey[] | undefined = $state()
    let keyModalOpen = $state(false)
    let editingKey: SSHClientKey | undefined = $state()
    let generateModalOpen = $state(false)

    async function load() {
        clientKeys = await api.getSshOwnKeys()
        if ($adminPermissions.configEdit) {
            knownHosts = await api.getSshKnownHosts()
        }
    }

    load().catch(async e => {
        error = await stringifyError(e)
    })

    async function run(action: () => Promise<unknown>) {
        error = undefined
        try {
            await action()
            await load()
        } catch (e) {
            error = await stringifyError(e)
        }
    }

    function openImportKey() {
        editingKey = undefined
        keyModalOpen = true
    }

    function openEditKey(key: SSHClientKey) {
        editingKey = key
        keyModalOpen = true
    }

    function saveKey(label: string, secretKey: string, isDefault: boolean) {
        const key = editingKey
        run(async () => {
            if (key) {
                await api.updateSshOwnKey({
                    id: key.id,
                    updateSSHClientKeyRequest: { label, isDefault },
                })
                return
            }
            if (isSecretRef(secretKey)) {
                await api.importSshOwnKeyReference({
                    importSshClientKeyReferenceRequest: {
                        label,
                        reference: secretKey,
                        isDefault,
                    },
                })
                return
            }
            await api.importSshOwnKey({
                importSshClientKeyRequest: { label, secretKey, isDefault },
            })
        })
    }

    function generateKey(label: string, kind: SSHClientKeyKind) {
        run(async () => {
            await api.generateSshOwnKey({
                generateSSHClientKeyRequest: { label, kind },
            })
        })
    }

    async function deleteKey(key: SSHClientKey) {
        await run(() => api.deleteSshOwnKey(key))
    }

    async function deleteHost(host: SSHKnownHost) {
        await run(() => api.deleteSshKnownHost(host))
    }
</script>

<div class="ssh-keys-page">
    <PageHeader
        title="SSH keys"
        subtitle="Keys Warpgate uses to sign in to targets, and the target host keys it trusts."
    >
        {#snippet actions()}
            {#if $adminPermissions.configEdit}
                <Button color="secondary" onclick={openImportKey}>
                    <Upload size={16} />
                    Import
                </Button>
                <Button
                    color="primary"
                    onclick={() => (generateModalOpen = true)}
                >
                    <Plus size={16} />
                    Generate key
                </Button>
            {/if}
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    {#if clientKeys}
        <section class="block">
            <div class="block-heading">
                <h2>Warpgate's own keys</h2>
                <p>
                    Add one of these public keys to
                    <code>~/.ssh/authorized_keys</code>
                    on the targets.
                </p>
            </div>

            {#if clientKeys.length}
                <ListSurface>
                    <div class="list-group">
                        {#each clientKeys as key (key.id)}
                            <div class="list-group-item">
                                <div class="row-lead">
                                    <div class="row-tile">
                                        <KeyRound size={16} />
                                    </div>
                                    <div class="row-text">
                                        <div class="title-line">
                                            <span class="row-title"
                                                >{key.label}</span
                                            >
                                            {#if key.isDefault}
                                                <StatusPill tone="accent"
                                                    >Default</StatusPill
                                                >
                                            {/if}
                                            {#if key.secretBackend}
                                                <Tag
                                                    title="Private key will be loaded from the secret backend on use"
                                                >
                                                    {key.secretBackend}
                                                </Tag>
                                            {/if}
                                        </div>
                                        <div class="row-sub">{key.kind}</div>
                                    </div>
                                </div>
                                {#if $adminPermissions.configEdit}
                                    <div class="row-end">
                                        <button
                                            type="button"
                                            class="btn btn-ghost btn-sm"
                                            onclick={() => openEditKey(key)}
                                        >
                                            <Pencil size={14} />
                                            Edit
                                        </button>
                                        <button
                                            type="button"
                                            class="btn btn-danger btn-sm"
                                            onclick={() => deleteKey(key)}
                                        >
                                            <Trash2 size={14} />
                                            Delete
                                        </button>
                                    </div>
                                {/if}
                                <div class="key-line">
                                    <code>{key.publicKey}</code>
                                    <button
                                        type="button"
                                        class="btn btn-secondary btn-sm"
                                        onclick={() =>
                                            copy(key.publicKey, 'Public key')}
                                    >
                                        <Copy size={14} />
                                        Copy
                                    </button>
                                </div>
                            </div>
                        {/each}
                    </div>
                </ListSurface>
            {:else}
                <EmptyState
                    title="No keys yet"
                    hint="Generate or import a key that Warpgate will offer to SSH targets"
                />
            {/if}
        </section>
    {/if}

    {#if keyModalOpen}
        <ClientKeyModal
            bind:isOpen={keyModalOpen}
            instance={editingKey}
            save={saveKey}
        />
    {/if}

    {#if generateModalOpen}
        <GenerateClientKeyModal
            bind:isOpen={generateModalOpen}
            save={generateKey}
        />
    {/if}

    {#if knownHosts}
        <section class="block">
            <div class="block-heading">
                <h2>
                    Known hosts
                    <span class="count">{knownHosts.length}</span>
                </h2>
                <p>Host keys Warpgate has accepted for its SSH targets.</p>
            </div>

            {#if knownHosts.length}
                <ListSurface>
                    <div class="list-group">
                        {#each knownHosts as host (host.id)}
                            <div class="list-group-item">
                                <div class="row-lead">
                                    <div class="row-tile">
                                        <Server size={16} />
                                    </div>
                                    <div class="row-text">
                                        <span class="row-title mono"
                                            >{host.host}:{host.port}</span
                                        >
                                        <span class="row-sub"
                                            >{host.keyType}</span
                                        >
                                    </div>
                                </div>
                                <div class="row-end">
                                    <button
                                        type="button"
                                        class="btn btn-danger btn-sm"
                                        onclick={() => deleteHost(host)}
                                        disabled={!$adminPermissions.configEdit}
                                    >
                                        <Trash2 size={14} />
                                        Delete
                                    </button>
                                </div>
                                <div class="key-line">
                                    <code>{host.keyType} {host.keyBase64}</code>
                                    <button
                                        type="button"
                                        class="btn btn-secondary btn-sm"
                                        onclick={() =>
                                            copy(
                                                `${host.keyType} ${host.keyBase64}`,
                                                'Host key',
                                            )}
                                    >
                                        <Copy size={14} />
                                        Copy
                                    </button>
                                </div>
                            </div>
                        {/each}
                    </div>
                </ListSurface>
            {:else}
                <EmptyState
                    title="No known hosts"
                    hint="Host keys appear here once Warpgate connects to an SSH target"
                />
            {/if}
        </section>
    {/if}
</div>

<style lang="scss">
    .ssh-keys-page {
        display: flex;
        flex-direction: column;
        gap: 12px;
        min-width: 0;
    }

    .block {
        display: flex;
        flex-direction: column;
        gap: 12px;
        min-width: 0;
    }

    .block-heading {
        display: flex;
        flex-direction: column;
        gap: 4px;

        h2 {
            margin: 0;
            display: flex;
            align-items: center;
            gap: 8px;
            font: 600 17px var(--wg-sans);
        }

        p {
            margin: 0;
            color: var(--wg-muted);
            font-size: 14px;
        }
    }

    .count {
        font: 500 12px var(--wg-mono);
        padding: 2px 8px;
        border-radius: 99px;
        background: var(--wg-surface2);
        color: var(--wg-muted);
    }

    .title-line {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 8px;
        min-width: 0;
    }

    .key-line {
        flex: 1 1 100%;
        display: flex;
        align-items: center;
        gap: 10px;
        min-width: 0;
        padding: 8px 8px 8px 12px;
        background: var(--wg-surface2);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius);

        code {
            flex: 1;
            min-width: 0;
            padding: 0;
            background: none;
            font: 400 12.5px var(--wg-mono);
            color: var(--wg-text);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .btn {
            flex: none;
        }
    }
</style>
