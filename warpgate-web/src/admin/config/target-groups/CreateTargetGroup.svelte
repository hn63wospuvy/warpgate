<script lang="ts">
    import { ArrowLeft } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import { api, type BootstrapThemeColor } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link, replace } from 'svelte-spa-router'
    import GroupFields from './GroupFields.svelte'

    let name = $state('')
    let description = $state('')
    let color = $state<BootstrapThemeColor | ''>('')
    let error: string | undefined = $state()

    async function save() {
        if (!name.trim()) {
            error = 'Name is required'
            return
        }

        error = undefined

        try {
            await api.createTargetGroup({
                targetGroupDataRequest: {
                    name: name.trim(),
                    description: description.trim() || undefined,
                    color: color || undefined,
                },
            })
            // Redirect to groups list
            replace('/config/target-groups')
        } catch (e) {
            error = await stringifyError(e)
            throw e
        }
    }
</script>

<div class="group-page">
    <PageHeader title="Add a target group">
        {#snippet back()}
            <a href="/config/target-groups" use:link>
                <ArrowLeft size={16} />
                Target groups
            </a>
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <form
        onsubmit={e => {
            e.preventDefault()
            save()
        }}
    >
        <GroupFields bind:name bind:description bind:color />

        <StickyActionBar>
            <a class="btn btn-secondary" href="/config/target-groups" use:link>
                Cancel
            </a>
            <AsyncButton click={save} color="primary">Create group</AsyncButton>
        </StickyActionBar>
    </form>
</div>

<style>
    .group-page {
        max-width: 780px;
        min-width: 0;
    }
</style>
