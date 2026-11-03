<script lang="ts">
    import { ArrowLeft } from '@lucide/svelte'
    import { Alert, FormGroup, Input } from '@sveltestrap/sveltestrap'
    import { type AdminRole, api } from 'admin/lib/api'
    import PermissionGate from 'admin/lib/PermissionGate.svelte'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link, replace } from 'svelte-spa-router'
    import { emptyPermissions } from '../lib/store'

    let error: string | null = $state(null)
    let role: AdminRole = $state({
        id: '',
        name: '',
        description: '',
        ...emptyPermissions(),
    })

    async function create() {
        try {
            const r = await api.createAdminRole({ adminRoleDataRequest: role })
            replace(`/config/admin-roles/${r.id}`)
        } catch (err) {
            error = await stringifyError(err)
        }
    }
</script>

<div class="create-page">
    <PageHeader
        title="Add an admin role"
        subtitle="Admin roles grant access to parts of this admin interface."
    >
        {#snippet back()}
            <a href="/config/admin-roles" use:link>
                <ArrowLeft size={16} />
                Admin roles
            </a>
        {/snippet}
    </PageHeader>

    <PermissionGate
        perm="adminRolesManage"
        message="You have no permission to manage admin roles."
    >
        <Section id="general" title="General">
            <FormGroup floating label="Name">
                <!-- svelte-ignore a11y_autofocus -->
                <Input class="mono-input" bind:value={role.name} autofocus />
            </FormGroup>

            <FormGroup floating label="Description">
                <Input bind:value={role.description} />
            </FormGroup>

            {#if error}
                <Alert color="danger">{error}</Alert>
            {/if}

            <div class="actions">
                <AsyncButton color="primary" click={create}>
                    Create admin role
                </AsyncButton>
            </div>
        </Section>
    </PermissionGate>
</div>

<style>
    .create-page {
        max-width: 780px;
        width: 100%;
    }

    .actions {
        display: flex;
        justify-content: flex-end;
    }
</style>
