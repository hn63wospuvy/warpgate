<script lang="ts">
    import { Alert } from '@sveltestrap/sveltestrap'
    import { api, type ParameterValues } from 'admin/lib/api'
    import PermissionGate from 'admin/lib/PermissionGate.svelte'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import Loadable from 'common/Loadable.svelte'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { reloadServerInfo } from 'gateway/lib/store'
    import AuthPolicyEditor from './users/AuthPolicyEditor.svelte'

    let parameters: ParameterValues | undefined = $state()

    let updateError: string | undefined = $state()

    let formEl: HTMLFormElement | undefined = $state()
    let formValid = $state(true)

    const initPromise = init()

    async function init() {
        parameters = await api.getParameters({})
        return parameters
    }

    function refreshValidity() {
        formValid = formEl?.checkValidity() ?? false
    }

    $effect(() => {
        // Validate once the form has rendered with loaded values.
        if (formEl && parameters) {
            refreshValidity()
        }
    })

    async function save() {
        if (!parameters) return
        updateError = undefined
        try {
            await api.updateParameters({
                parameterUpdate: {
                    defaultCredentialPolicy: parameters.defaultCredentialPolicy,
                },
            })
            await reloadServerInfo()
        } catch (err) {
            updateError = await stringifyError(err)
        }
    }
</script>

<div class="policies-page">
    <PageHeader
        title="Policies"
        subtitle="Which credentials new users must present for each protocol."
    />

    <PermissionGate
        perm="configEdit"
        message="You have no permission to edit global parameters."
    >
        {#if updateError}
            <Alert
                color="danger"
                dismissible
                onclose={() => {
                    updateError = undefined
                }}
            >
                {updateError}
            </Alert>
        {/if}
        <Loadable promise={initPromise}>
            {#snippet children(parameters)}
                {#if parameters}
                    <form
                        bind:this={formEl}
                        oninput={refreshValidity}
                        onchange={refreshValidity}
                        onsubmit={e => {
                            e.preventDefault()
                            save()
                        }}
                    >
                        <Section
                            id="default-auth-policy"
                            title="Default auth policy for new users"
                            description="Applied to users created from now on. Existing users keep their own policy."
                        >
                            <AuthPolicyEditor
                                bind:value={parameters.defaultCredentialPolicy}
                                globalParameters={parameters}
                            />
                        </Section>

                        <StickyActionBar>
                            <AsyncButton
                                type="button"
                                color="primary"
                                disabled={!formValid}
                                click={save}
                            >
                                Save changes
                            </AsyncButton>
                        </StickyActionBar>
                    </form>
                {/if}
            {/snippet}
        </Loadable>
    </PermissionGate>
</div>

<style>
    .policies-page {
        width: 100%;
        max-width: 780px;
        min-width: 0;
    }
</style>
