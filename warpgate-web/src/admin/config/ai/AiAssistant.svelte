<script lang="ts">
    import { Pencil, Plus, Sparkles, Trash2 } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import {
        type AiProvider,
        type AiProviderDataRequest,
        type AiSettings,
        api,
    } from 'admin/lib/api'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { showToast } from 'common/ui/toast'
    import ListSurface from '../ui/ListSurface.svelte'
    import StatusPill from '../ui/StatusPill.svelte'
    import Tag from '../ui/Tag.svelte'
    import AiProviderModal from './AiProviderModal.svelte'

    let settings: AiSettings | undefined = $state()
    let providers: AiProvider[] = $state([])
    let loaded = $state(false)
    let error: string | undefined = $state()
    let savingSettings = $state(false)

    let modalOpen = $state(false)
    let editing: AiProvider | undefined = $state()

    const PROTOCOL_LABELS: Record<string, string> = {
        openai: 'OpenAI-compatible',
        anthropic: 'Anthropic',
    }

    async function load() {
        error = undefined
        try {
            const [s, p] = await Promise.all([
                api.getAiSettings(),
                api.getAiProviders(),
            ])
            settings = s
            providers = p
        } catch (e) {
            error = await stringifyError(e)
        } finally {
            loaded = true
        }
    }

    load()

    async function updateSettings(patch: Partial<AiSettings>) {
        if (!settings) {
            return
        }
        const previous = settings
        settings = { ...settings, ...patch }
        savingSettings = true
        error = undefined
        try {
            settings = await api.updateAiSettings({ aiSettings: settings })
        } catch (e) {
            settings = previous
            error = await stringifyError(e)
        } finally {
            savingSettings = false
        }
    }

    function openCreate() {
        editing = undefined
        modalOpen = true
    }

    function openEdit(provider: AiProvider) {
        editing = provider
        modalOpen = true
    }

    async function save(request: AiProviderDataRequest): Promise<void> {
        if (editing) {
            await api.updateAiProvider({
                id: editing.id,
                aiProviderDataRequest: request,
            })
        } else {
            await api.createAiProvider({ aiProviderDataRequest: request })
        }
        showToast(editing ? 'Provider saved' : 'Provider added')
        await load()
    }

    async function remove(provider: AiProvider) {
        if (!confirm(`Delete the AI provider "${provider.name}"?`)) {
            return
        }
        error = undefined
        try {
            await api.deleteAiProvider({ id: provider.id })
            showToast('Provider deleted')
        } catch (e) {
            error = await stringifyError(e)
        }
        await load()
    }
</script>

<div class="ai-page">
    <PageHeader
        title="AI assistant"
        subtitle="Let users ask an AI for shell commands in the browser SSH terminal."
    >
        {#snippet actions()}
            <button type="button" class="btn btn-primary" onclick={openCreate}>
                <Plus size={16} />
                Add provider
            </button>
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    {#if settings}
        <div class="settings-card">
            {@render toggle(
                'aiEnabled',
                'Enable the AI assistant',
                'Shows the AI panel in the web SSH terminal for all users.',
                settings.enabled,
                v => updateSettings({ enabled: v }),
            )}
            {@render toggle(
                'aiAllowAutoRun',
                'Allow auto mode',
                'Users may let the assistant run commands it rates as safe without reviewing each one. Risky commands always need a click.',
                settings.allowAutoRun,
                v => updateSettings({ allowAutoRun: v }),
            )}
            {@render toggle(
                'aiSendTerminalOutput',
                'Send terminal output',
                'Share the visible screen and command output with the AI provider so it can assess results. Secrets are redacted on a best-effort basis.',
                settings.sendTerminalOutput,
                v => updateSettings({ sendTerminalOutput: v }),
            )}
        </div>
    {/if}

    <h2 class="section-title">Providers</h2>

    <ListSurface>
        <div class="list-group">
            {#each providers as provider (provider.id)}
                <div class="list-group-item">
                    <div class="row-lead">
                        <div class="row-tile accent">
                            <Sparkles size={16} />
                        </div>
                        <div class="row-text">
                            <span class="row-title">{provider.name}</span>
                            <span class="row-sub" title={provider.baseUrl}>
                                {provider.baseUrl}
                            </span>
                        </div>
                    </div>
                    <Tag
                        >{PROTOCOL_LABELS[provider.protocol] ??
                            provider.protocol}</Tag
                    >
                    <span class="row-meta">
                        {provider.allowedModels.length}
                        {provider.allowedModels.length === 1
                            ? 'model'
                            : 'models'}
                    </span>
                    {#if provider.enabled}
                        <StatusPill tone="ok">Enabled</StatusPill>
                    {:else}
                        <StatusPill>Disabled</StatusPill>
                    {/if}
                    <div class="row-end">
                        <button
                            type="button"
                            class="btn btn-ghost btn-sm"
                            onclick={() => openEdit(provider)}
                        >
                            <Pencil size={14} />
                            Edit
                        </button>
                        <button
                            type="button"
                            class="btn btn-danger btn-sm"
                            onclick={() => remove(provider)}
                        >
                            <Trash2 size={14} />
                            Delete
                        </button>
                    </div>
                </div>
            {:else}
                {#if loaded}
                    <div class="list-group-item">
                        <EmptyState
                            title="No providers yet"
                            hint="Add an OpenAI-compatible (OpenAI, Ollama, vLLM, LiteLLM…) or Anthropic provider and choose the models users may pick."
                        />
                    </div>
                {/if}
            {/each}
        </div>
    </ListSurface>
</div>

{#snippet toggle(
    id: string,
    label: string,
    help: string,
    checked: boolean,
    onchange: (value: boolean) => void,
)}
    <label class="toggle-row" for={id}>
        <div class="toggle-text">
            <span class="toggle-label">{label}</span>
            <span class="toggle-help">{help}</span>
        </div>
        <span class="form-check form-switch mb-0">
            <input
                {id}
                class="form-check-input"
                type="checkbox"
                role="switch"
                aria-checked={checked}
                {checked}
                disabled={savingSettings}
                onchange={e => onchange(e.currentTarget.checked)}
            >
        </span>
    </label>
{/snippet}

{#if modalOpen}
    <AiProviderModal bind:isOpen={modalOpen} instance={editing} {save} />
{/if}

<style lang="scss">
    .ai-page {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }

    .settings-card {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        margin-bottom: 28px;
        overflow: hidden;
    }

    .toggle-row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 16px;
        padding: 14px 18px;
        margin: 0;
        cursor: pointer;

        & + .toggle-row {
            border-top: 1px solid var(--wg-line);
        }

        .form-check-input {
            width: 2.5em;
            height: 1.35em;
            margin: 0;
        }
    }

    .toggle-text {
        display: flex;
        flex-direction: column;
        gap: 2px;
        min-width: 0;
    }

    .toggle-label {
        font: 600 15px var(--wg-sans);
        color: var(--wg-text);
    }

    .toggle-help {
        font-size: 13px;
        color: var(--wg-muted);
        line-height: 1.4;
    }

    .section-title {
        font: 600 17px var(--wg-sans);
        margin: 0 0 12px;
    }
</style>
