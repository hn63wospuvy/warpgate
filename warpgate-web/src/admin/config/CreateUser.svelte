<script lang="ts">
    import { ArrowLeft } from '@lucide/svelte'
    import { Alert, Form, FormGroup } from '@sveltestrap/sveltestrap'
    import { api } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link, replace } from 'svelte-spa-router'
    import { adminPermissions } from '../lib/store'

    let error: string | null = $state(null)
    let username = $state('')
    let email = $state('')

    async function create() {
        try {
            const user = await api.createUser({
                createUserRequest: {
                    username,
                    email: email.trim() || undefined,
                },
            })
            replace(`/config/users/${user.id}`)
        } catch (err) {
            error = await stringifyError(err)
        }
    }
</script>

<div class="create-user">
    <PageHeader
        title="Add a user"
        subtitle="Credentials, roles and policies can be set up once the user exists."
    >
        {#snippet back()}
            <a href="/config/users" use:link>
                <ArrowLeft size={16} />
                Users &amp; roles
            </a>
        {/snippet}
    </PageHeader>

    {#if !$adminPermissions.usersCreate}
        <Alert color="warning"
            >You do not have permission to create users.</Alert
        >
    {/if}

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <Form>
        <Section id="user" title="User" hideHeading>
            <FormGroup floating label="Username" class="mb-0">
                <input
                    class="form-control mono"
                    required
                    placeholder="e.g. alice"
                    bind:value={username}
                >
            </FormGroup>

            <FormGroup floating label="Email (optional)" class="mb-0">
                <input
                    class="form-control"
                    type="email"
                    autocomplete="off"
                    placeholder="e.g. alice@example.com"
                    bind:value={email}
                >
            </FormGroup>

            <div class="actions">
                <AsyncButton
                    color="primary"
                    click={create}
                    disabled={!$adminPermissions.usersCreate}
                >
                    Create user
                </AsyncButton>
            </div>
        </Section>
    </Form>
</div>

<style>
    .create-user {
        max-width: 560px;
        width: 100%;
    }

    .actions {
        display: flex;
        justify-content: flex-end;
    }
</style>
