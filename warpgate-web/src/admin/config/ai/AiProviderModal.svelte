<script lang="ts">
    import { RefreshCw, Search } from '@lucide/svelte'
    import {
        Alert,
        Button,
        Form,
        FormGroup,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import type {
        AiModelInfo,
        AiProtocol,
        AiProvider,
        AiProviderDataRequest,
    } from 'admin/lib/api'
    import { api } from 'admin/lib/api'
    import { stringifyError } from 'common/errors'
    import SecretRefInput, { isSecretRef } from 'common/SecretRefInput.svelte'
    import { SvelteSet } from 'svelte/reactivity'
    import Segmented from '../ui/Segmented.svelte'

    interface Props {
        isOpen: boolean
        instance?: AiProvider
        save: (request: AiProviderDataRequest) => Promise<void>
    }

    let { isOpen = $bindable(true), instance, save }: Props = $props()

    const PLACEHOLDERS: Record<AiProtocol, string> = {
        openai: 'https://api.openai.com/v1',
        anthropic: 'https://api.anthropic.com',
    }

    let validated = $state(false)
    let saving = $state(false)
    let saveError: string | undefined = $state()

    let name = $state('')
    let protocol: AiProtocol = $state('openai')
    let baseUrl = $state('')
    let apiKey = $state('')
    let enabled = $state(true)
    const allowed = new SvelteSet<string>()

    let available: AiModelInfo[] | undefined = $state()
    let loadingModels = $state(false)
    let modelsError: string | undefined = $state()
    let search = $state('')

    function reset() {
        name = instance?.name ?? ''
        protocol = instance?.protocol ?? 'openai'
        baseUrl = instance?.baseUrl ?? ''
        apiKey = instance?.apiKey ?? ''
        enabled = instance?.enabled ?? true
        allowed.clear()
        for (const model of instance?.allowedModels ?? []) {
            allowed.add(model)
        }
        available = undefined
        modelsError = undefined
        saveError = undefined
        search = ''
    }

    interface ModelRow {
        id: string
        displayName?: string
        listed: boolean
    }

    // Allowed models the provider no longer lists stay visible so they can be removed
    const rows: ModelRow[] = $derived.by(() => {
        const listed: ModelRow[] = (available ?? []).map(m => ({
            id: m.id,
            displayName: m.displayName,
            listed: true,
        }))
        const ids = new Set(listed.map(m => m.id))
        const unlisted: ModelRow[] = [...allowed]
            .filter(id => !ids.has(id))
            .sort()
            .map(id => ({ id, listed: available === undefined }))
        return [...unlisted, ...listed]
    })

    const filtered = $derived.by(() => {
        const q = search.trim().toLowerCase()
        if (!q) {
            return rows
        }
        return rows.filter(
            r =>
                r.id.toLowerCase().includes(q) ||
                (r.displayName ?? '').toLowerCase().includes(q),
        )
    })

    const allFilteredSelected = $derived(
        filtered.length > 0 && filtered.every(r => allowed.has(r.id)),
    )

    function toggleAll() {
        const select = !allFilteredSelected
        for (const row of filtered) {
            if (select) {
                allowed.add(row.id)
            } else {
                allowed.delete(row.id)
            }
        }
    }

    function toggle(id: string, on: boolean) {
        if (on) {
            allowed.add(id)
        } else {
            allowed.delete(id)
        }
    }

    const REENTER_KEY = 'Re-enter the API key when changing the server URL.'

    // Mirrors the server's normalization: scheme and host lowercased, no
    // default port, no trailing slash, no /v1 for Anthropic
    function normalizeUrl(p: AiProtocol, url: string): string {
        let base = url.trim().replace(/\/+$/, '')
        if (p === 'anthropic') {
            base = base.replace(/\/v1$/, '')
        }
        try {
            return new URL(base).href.replace(/\/+$/, '')
        } catch {
            return base
        }
    }

    const urlChanged = $derived(
        !!instance &&
            normalizeUrl(protocol, baseUrl) !==
                normalizeUrl(instance.protocol, instance.baseUrl),
    )
    // The request would reuse the stored key: a blank inline key, or the
    // stored reference. The server only sends that key to the stored URL.
    const keyReused = $derived(
        !!instance &&
            (apiKey === ''
                ? !isSecretRef(instance.apiKey)
                : apiKey === instance.apiKey && isSecretRef(apiKey)),
    )
    const keyRequired = $derived(urlChanged && keyReused)

    async function loadModels() {
        if (keyRequired) {
            modelsError = REENTER_KEY
            return
        }
        loadingModels = true
        modelsError = undefined
        try {
            const result = await api.discoverAiModels({
                aiDiscoverModelsRequest: {
                    protocol,
                    baseUrl,
                    apiKey,
                    providerId: instance?.id,
                },
            })
            available = result.models
        } catch (e) {
            modelsError = await stringifyError(e)
        } finally {
            loadingModels = false
        }
    }

    // Native validation gates submit, so this only runs with a valid form.
    async function _save() {
        if (keyRequired) {
            saveError = REENTER_KEY
            return
        }
        saving = true
        saveError = undefined
        try {
            await save({
                name: name.trim(),
                protocol,
                baseUrl: baseUrl.trim(),
                apiKey,
                enabled,
                allowedModels: [...allowed],
            })
            isOpen = false
        } catch (e) {
            saveError = await stringifyError(e)
        } finally {
            saving = false
        }
    }

    function _cancel() {
        isOpen = false
    }
</script>

<Modal toggle={_cancel} {isOpen} on:open={reset} class="wg-config" size="lg">
    <ModalHeader toggle={_cancel}>
        {instance ? `Edit ${instance.name}` : 'Add an AI provider'}
    </ModalHeader>
    <Form
        {validated}
        on:submit={e => {
            _save()
            e.preventDefault()
        }}
    >
        <ModalBody>
            {#if saveError}
                <Alert color="danger">{saveError}</Alert>
            {/if}

            <div class="grid">
                <FormGroup floating label="Name" class="mb-0">
                    <Input
                        type="text"
                        required
                        maxlength={128}
                        bind:value={name}
                    />
                </FormGroup>
                <div class="field">
                    <span class="field-label">API</span>
                    <Segmented
                        ariaLabel="Provider API"
                        bind:value={protocol}
                        options={[
                            { value: 'openai', label: 'OpenAI-compatible' },
                            { value: 'anthropic', label: 'Anthropic' },
                        ]}
                    />
                </div>
            </div>

            <div class="group">
                <FormGroup floating label="Base URL" class="mb-0">
                    <Input
                        type="url"
                        class="mono"
                        required
                        placeholder={PLACEHOLDERS[protocol]}
                        bind:value={baseUrl}
                    />
                </FormGroup>
                <div class="form-text mt-0">
                    {#if protocol === 'openai'}
                        The API root including the version, e.g.
                        <code>https://api.openai.com/v1</code>
                        or
                        <code>http://localhost:11434/v1</code>
                        for Ollama.
                    {:else}
                        e.g. <code>https://api.anthropic.com</code>
                    {/if}
                </div>

                <SecretRefInput
                    bind:value={apiKey}
                    inlineLabel="API key"
                    intendedUsage={instance
                        ? {
                              kind: 'AiProvider',
                              id: instance.id,
                              name: instance.name,
                          }
                        : undefined}
                />
                {#if keyRequired}
                    <div class="form-text key-hint key-required" role="alert">
                        The server URL changed. {REENTER_KEY}
                    </div>
                {:else if instance && !urlChanged}
                    <div class="form-text key-hint">
                        Leave blank to keep the stored key.
                    </div>
                {/if}

                <Input type="switch" label="Enabled" bind:checked={enabled} />
            </div>

            <div class="group">
                <div class="models-head">
                    <div class="field-label">
                        Allowed models
                        <span class="count">{allowed.size} selected</span>
                    </div>
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        disabled={!baseUrl || loadingModels || keyRequired}
                        onclick={loadModels}
                    >
                        <RefreshCw
                            size={14}
                            class={loadingModels ? 'spin' : ''}
                        />
                        {available ? 'Reload models' : 'Load models'}
                    </button>
                </div>

                {#if modelsError}
                    <Alert color="danger" class="mb-0">{modelsError}</Alert>
                {/if}

                {#if rows.length}
                    <div class="models-tools">
                        <div class="search">
                            <Search size={14} />
                            <input
                                class="form-control"
                                type="search"
                                placeholder="Search models"
                                aria-label="Search models"
                                bind:value={search}
                            >
                        </div>
                        <button
                            type="button"
                            class="btn btn-ghost btn-sm"
                            disabled={!filtered.length}
                            onclick={toggleAll}
                        >
                            {allFilteredSelected ? 'Select none' : 'Select all'}
                        </button>
                    </div>
                    <fieldset class="models">
                        <legend class="visually-hidden">Allowed models</legend>
                        {#each filtered as row (row.id)}
                            <label class="model">
                                <input
                                    class="form-check-input"
                                    type="checkbox"
                                    checked={allowed.has(row.id)}
                                    onchange={e =>
                                        toggle(row.id, e.currentTarget.checked)}
                                >
                                <span class="model-id">{row.id}</span>
                                {#if row.displayName}
                                    <span class="model-name"
                                        >{row.displayName}</span
                                    >
                                {/if}
                                {#if !row.listed}
                                    <span class="not-listed">not listed</span>
                                {/if}
                            </label>
                        {:else}
                            <div class="models-empty">No matching models</div>
                        {/each}
                    </fieldset>
                {:else if available}
                    <div class="form-text">The provider lists no models.</div>
                {:else}
                    <div class="form-text">
                        Load the provider's models to choose which ones users
                        may pick.
                    </div>
                {/if}
            </div>
        </ModalBody>

        <ModalFooter>
            <Button class="modal-button" color="secondary" on:click={_cancel}>
                Cancel
            </Button>
            <Button
                type="submit"
                color="primary"
                class="modal-button"
                disabled={saving}
                on:click={() => (validated = true)}
            >
                Save
            </Button>
        </ModalFooter>
    </Form>
</Modal>

<style lang="scss">
    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
        gap: 14px;
        align-items: start;
    }

    .group {
        display: flex;
        flex-direction: column;
        gap: 12px;
        margin-top: 16px;
        padding-top: 16px;
        border-top: 1px solid var(--wg-line);
    }

    .field {
        display: flex;
        flex-direction: column;
        gap: 6px;
        min-width: 0;
    }

    .field-label {
        font: 500 13px var(--wg-sans);
    }

    .key-hint {
        margin-top: -10px;
    }

    .key-required {
        color: var(--wg-warn);
        font-weight: 500;
    }

    .count {
        margin-left: 6px;
        color: var(--wg-muted);
        font-weight: 400;
    }

    .models-head,
    .models-tools {
        display: flex;
        align-items: center;
        justify-content: space-between;
        flex-wrap: wrap;
        gap: 10px;
    }

    .search {
        position: relative;
        flex: 1 1 200px;
        min-width: 0;
        color: var(--wg-muted);

        :global(svg) {
            position: absolute;
            left: 12px;
            top: 50%;
            transform: translateY(-50%);
            pointer-events: none;
        }

        input {
            padding-left: 34px;
        }
    }

    .models {
        min-width: 0;
        margin: 0;
        padding: 0;
        max-height: 300px;
        overflow-y: auto;
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius);
        background: var(--wg-surface);
    }

    .model {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 4px 10px;
        padding: 8px 12px;
        margin: 0;
        cursor: pointer;

        & + .model {
            border-top: 1px solid var(--wg-line);
        }

        &:hover {
            background: var(--wg-surface2);
        }

        .form-check-input {
            margin: 0;
            flex: none;
        }
    }

    .model-id {
        font: 400 13px var(--wg-mono);
        overflow-wrap: anywhere;
        min-width: 0;
    }

    .model-name {
        font-size: 12px;
        color: var(--wg-muted);
    }

    .not-listed {
        font: 600 11px var(--wg-sans);
        color: var(--wg-warn);
        background: var(--wg-warn-soft);
        border-radius: 99px;
        padding: 2px 8px;
    }

    .models-empty {
        padding: 12px;
        font-size: 13px;
        color: var(--wg-muted);
    }

    :global(.spin) {
        animation: ai-spin 1s linear infinite;
    }

    @keyframes ai-spin {
        to {
            transform: rotate(360deg);
        }
    }
</style>
