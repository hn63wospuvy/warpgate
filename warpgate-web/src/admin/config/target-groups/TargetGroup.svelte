<script lang="ts">
    import { ArrowLeft } from '@lucide/svelte'
    import { Alert, Button } from '@sveltestrap/sveltestrap'
    import {
        api,
        type BootstrapThemeColor,
        type TargetGroup,
    } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import Loadable from 'common/Loadable.svelte'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link, replace } from 'svelte-spa-router'
    import GroupFields from './GroupFields.svelte'

    interface Props {
        params: { id: string }
    }

    let { params }: Props = $props()
    let groupId = $derived(params.id)

    let group: TargetGroup | undefined = $state()
    let error: string | undefined = $state()
    let saving = $state(false)

    let name = $state('')
    let description = $state('')
    let color = $state<BootstrapThemeColor | ''>('')

    const initPromise = init()

    async function init() {
        try {
            group = await api.getTargetGroup({ id: groupId })
            name = group.name
            description = group.description
            color = group.color ?? ''
        } catch (e) {
            error = await stringifyError(e)
            throw e
        }
    }

    async function update() {
        if (!group) {
            return
        }

        saving = true
        error = undefined

        try {
            await api.updateTargetGroup({
                id: groupId,
                targetGroupDataRequest: {
                    name,
                    description: description || undefined,
                    color: color || undefined,
                },
            })
        } catch (e) {
            error = await stringifyError(e)
            throw e
        } finally {
            saving = false
        }
    }

    async function remove() {
        if (!group || !confirm(`Delete target group "${group.name}"?`)) {
            return
        }

        try {
            await api.deleteTargetGroup({ id: groupId })
            // Redirect to groups list
            replace('/config/target-groups')
        } catch (e) {
            error = await stringifyError(e)
            throw e
        }
    }
</script>

<div class="group-page">
    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}
    <Loadable promise={initPromise}>
        {#if group}
            <PageHeader title={group.name} subtitle="Target group">
                {#snippet back()}
                    <a href="/config/target-groups" use:link>
                        <ArrowLeft size={16} />
                        Target groups
                    </a>
                {/snippet}
            </PageHeader>

            <form
                onsubmit={e => {
                    e.preventDefault()
                    update()
                }}
            >
                <GroupFields
                    bind:name
                    bind:description
                    bind:color
                    disabled={saving}
                />

                <StickyActionBar>
                    {#snippet start()}
                        <a
                            class="btn btn-secondary"
                            href="/config/targets"
                            use:link
                        >
                            All targets
                        </a>
                    {/snippet}
                    <Button
                        color="danger"
                        onclick={remove}
                        disabled={!$adminPermissions.targetsDelete}
                    >
                        Remove
                    </Button>
                    <AsyncButton
                        click={update}
                        color="primary"
                        disabled={!$adminPermissions.targetsEdit}
                    >
                        Save changes
                    </AsyncButton>
                </StickyActionBar>
            </form>
        {/if}
    </Loadable>
</div>

<style>
    .group-page {
        max-width: 780px;
        min-width: 0;
    }
</style>
