<script lang="ts">
    import { Pencil, Plus, Trash2, Vault } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import {
        api,
        type CheckHealthResponse,
        type SecretBackend,
        type SecretBackendRequest,
    } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import ItemList, { type PaginatedResponse } from 'common/ItemList.svelte'
    import { invalidateSecretBackends } from 'common/SecretRefInput.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { from, map, type Observable } from 'rxjs'
    import { SvelteMap } from 'svelte/reactivity'
    import firstBy from 'thenby'
    import ListSurface from '../ui/ListSurface.svelte'
    import StatusPill from '../ui/StatusPill.svelte'
    import Tag from '../ui/Tag.svelte'
    import SecretBackendModal from './SecretBackendModal.svelte'

    let error: string | undefined = $state()
    let health = new SvelteMap<string, CheckHealthResponse>()
    let modalOpen = $state(false)
    let editing: SecretBackend | undefined = $state()
    let gen = $state(0)

    function load(): Observable<PaginatedResponse<SecretBackend>> {
        return from(api.getSecretBackends()).pipe(
            map(items => {
                for (const b of items) {
                    checkHealth(b)
                }
                const sorted = items.sort(firstBy(x => x.name))
                return {
                    items: sorted,
                    offset: 0,
                    total: sorted.length,
                }
            }),
        )
    }

    async function checkHealth(backend: SecretBackend) {
        try {
            health.set(
                backend.id,
                await api.checkSecretBackendHealth({
                    id: backend.id,
                }),
            )
        } catch (e) {
            health.set(backend.id, { error: await stringifyError(e) })
        }
    }

    async function runAndInvalidate(action: () => Promise<unknown>) {
        error = undefined
        try {
            await action()
            invalidateSecretBackends()
        } catch (e) {
            error = await stringifyError(e)
        }
    }

    function openCreate() {
        editing = undefined
        modalOpen = true
    }

    function openEdit(backend: SecretBackend) {
        editing = backend
        modalOpen = true
    }

    function save(request: SecretBackendRequest) {
        const backend = editing
        runAndInvalidate(async () => {
            if (backend) {
                await api.updateSecretBackend({
                    id: backend.id,
                    secretBackendRequest: request,
                })
            } else {
                await api.createSecretBackend({ secretBackendRequest: request })
            }
            gen++
        })
    }

    async function remove(backend: SecretBackend) {
        if (!confirm('Delete this secret backend?')) {
            return
        }
        await runAndInvalidate(() =>
            api.deleteSecretBackend({ id: backend.id }),
        )
        gen++
    }
</script>

<div class="secret-backends-page">
    <PageHeader
        title="Secret backends"
        subtitle="Vault / OpenBao connections for referencing passwords and private keys."
    >
        {#snippet actions()}
            {#if $adminPermissions.configEdit}
                <button
                    type="button"
                    class="btn btn-primary"
                    onclick={openCreate}
                >
                    <Plus size={16} />
                    Add secret backend
                </button>
            {/if}
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <ListSurface>
        {#key gen}
            <ItemList {load} showSearch={false}>
                {#snippet item(backend)}
                    {@const probe = health.get(backend.id)}
                    <div class="list-group-item">
                        <div class="row-lead">
                            <div class="row-tile">
                                <Vault size={16} />
                            </div>
                            <div class="row-text">
                                <span class="row-title mono"
                                    >{backend.name}</span
                                >
                                <span class="row-sub" title={backend.address}>
                                    {backend.address}
                                    {#if backend.namespace}
                                        · namespace {backend.namespace}
                                    {/if}
                                    · {backend.auth.method}
                                </span>
                                {#if probe?.error}
                                    <span class="probe-error"
                                        >{probe.error}</span
                                    >
                                {/if}
                            </div>
                        </div>
                        <Tag>{backend.backendType}</Tag>
                        {#if probe?.error}
                            <StatusPill tone="danger" title={probe.error}>
                                Unhealthy
                            </StatusPill>
                        {:else if probe}
                            <StatusPill tone="ok">Healthy</StatusPill>
                        {:else}
                            <StatusPill>Checking…</StatusPill>
                        {/if}
                        {#if $adminPermissions.configEdit}
                            <div class="row-end">
                                <button
                                    type="button"
                                    class="btn btn-ghost btn-sm"
                                    onclick={() => openEdit(backend)}
                                >
                                    <Pencil size={14} />
                                    Edit
                                </button>
                                <button
                                    type="button"
                                    class="btn btn-danger btn-sm"
                                    onclick={() => remove(backend)}
                                >
                                    <Trash2 size={14} />
                                    Delete
                                </button>
                            </div>
                        {/if}
                    </div>
                {/snippet}
                {#snippet empty()}
                    <EmptyState
                        title="None yet"
                        hint="Secret backends let you reference passwords and private keys from Vault / OpenBao"
                    />
                {/snippet}
            </ItemList>
        {/key}
    </ListSurface>
</div>

{#if modalOpen}
    <SecretBackendModal bind:isOpen={modalOpen} instance={editing} {save} />
{/if}

<style>
    .secret-backends-page {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }

    .probe-error {
        font-size: 12px;
        color: var(--wg-danger);
        overflow-wrap: anywhere;
    }
</style>
