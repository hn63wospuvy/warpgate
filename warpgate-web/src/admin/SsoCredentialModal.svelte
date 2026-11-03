<script lang="ts">
    import {
        Alert,
        Button,
        Form,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import Loadable from 'common/Loadable.svelte'
    import { api } from 'gateway/lib/api'
    import type { ExistingSsoCredential } from './lib/api'

    interface Props {
        isOpen: boolean
        instance: ExistingSsoCredential | null
        save: (provider: string | null, email: string) => void
    }

    let { isOpen = $bindable(true), instance, save }: Props = $props()

    let provider: string | null = $state(null)
    let email: string = $state('')
    let validated = $state(false)

    function _save() {
        if (!email) {
            return
        }
        isOpen = false
        save(provider, email)
    }

    function _cancel() {
        isOpen = false
    }
</script>

<Modal
    class="wg-config"
    toggle={_cancel}
    {isOpen}
    on:open={() => {
        if (instance) {
            provider = instance.provider ?? null
            email = instance.email
        }
    }}
>
    <ModalHeader toggle={_cancel}>
        {instance ? 'Edit single sign-on' : 'Link single sign-on'}
    </ModalHeader>
    <Form
        {validated}
        on:submit={e => {
            _save()
            e.preventDefault()
        }}
    >
        <ModalBody>
            <div class="fields">
                <div class="field">
                    <label class="form-label" for="sso-email-input">
                        E-mail
                    </label>
                    <Input
                        id="sso-email-input"
                        type="email"
                        required
                        placeholder="alice@example.com"
                        bind:value={email}
                    />
                </div>

                <Loadable promise={api.getSsoProviders()}>
                    {#snippet children(providers)}
                        {#if !providers.length}
                            <Alert color="warning" class="mb-0">
                                You don't have any SSO providers configured. Add
                                them to your config file first.
                            </Alert>
                        {/if}
                        <div class="field">
                            <label class="form-label" for="sso-provider-input">
                                SSO provider
                            </label>
                            <Input
                                id="sso-provider-input"
                                bind:value={provider}
                                type="select"
                            >
                                <option value={null} selected>Any</option>
                                {#each providers as provider (provider.name)}
                                    <option value={provider.name}>
                                        {provider.label ?? provider.name}
                                    </option>
                                {/each}
                            </Input>
                        </div>
                    {/snippet}
                </Loadable>
            </div>
        </ModalBody>
        <ModalFooter>
            <Button
                type="button"
                class="modal-button"
                color="secondary"
                on:click={_cancel}
            >
                Cancel
            </Button>
            <Button
                type="submit"
                color="primary"
                class="modal-button"
                on:click={() => (validated = true)}
            >
                Save
            </Button>
        </ModalFooter>
    </Form>
</Modal>

<style>
    .fields {
        display: flex;
        flex-direction: column;
        gap: 14px;
    }

    .field {
        display: flex;
        flex-direction: column;
        gap: 6px;
    }

    .field :global(.form-label) {
        margin: 0;
    }
</style>
