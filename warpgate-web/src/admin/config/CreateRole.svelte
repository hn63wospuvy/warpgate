<script lang="ts">
    import { ArrowLeft } from '@lucide/svelte'
    import { Alert, Form, FormGroup } from '@sveltestrap/sveltestrap'
    import { api } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link, replace } from 'svelte-spa-router'

    let error: string | null = $state(null)
    let name = $state('')

    async function create() {
        try {
            const role = await api.createRole({
                roleDataRequest: {
                    name,
                    isDefault: false,
                },
            })
            replace(`/config/access-roles/${role.id}`)
        } catch (err) {
            error = await stringifyError(err)
        }
    }
</script>

<div class="create-page">
    <PageHeader
        title="Add a role"
        subtitle="Roles decide which targets their members can reach."
    >
        {#snippet back()}
            <a href="/config/access-roles" use:link>
                <ArrowLeft size={16} />
                Roles
            </a>
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <Form>
        <Section id="general" title="General">
            <FormGroup floating label="Name">
                <!-- svelte-ignore a11y_autofocus -->
                <input
                    class="form-control mono-input"
                    bind:value={name}
                    required
                    autofocus
                >
            </FormGroup>

            <div class="actions">
                <AsyncButton color="primary" click={create}>
                    Create role
                </AsyncButton>
            </div>
        </Section>
    </Form>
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
