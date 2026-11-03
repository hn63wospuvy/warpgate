<script lang="ts">
    import {
        Button,
        Form,
        FormGroup,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'

    import type { SSHClientKey } from 'admin/lib/api'
    import SecretRefInput from 'common/SecretRefInput.svelte'
    import Segmented from './ui/Segmented.svelte'

    interface Props {
        isOpen: boolean
        instance?: SSHClientKey
        save: (label: string, secretKey: string, isDefault: boolean) => void
    }

    let { isOpen = $bindable(true), instance, save }: Props = $props()

    let field: HTMLInputElement | undefined = $state()
    let label = $state('')
    let secretKey = $state('')
    let isDefault = $state(false)
    let validated = $state(false)
    let keySource = $state<'paste' | 'reference'>('paste')

    function changeKeySource(source: string) {
        keySource = source === 'reference' ? 'reference' : 'paste'
        secretKey = ''
    }

    function _save() {
        if (!label || (!instance && !secretKey)) {
            return
        }
        isOpen = false
        save(label, secretKey, isDefault)
    }

    function _cancel() {
        isOpen = false
    }
</script>

<Modal
    toggle={_cancel}
    {isOpen}
    class="wg-config"
    on:open={() => {
        label = instance?.label ?? ''
        secretKey = ''
        isDefault = instance?.isDefault ?? false
        keySource = 'paste'
        field?.focus()
    }}
>
    <ModalHeader toggle={_cancel}>
        {instance ? 'Edit SSH key' : 'Import an SSH key'}
    </ModalHeader>
    <Form
        {validated}
        on:submit={e => {
            _save()
            e.preventDefault()
        }}
    >
        <ModalBody>
            <FormGroup floating label="Label">
                <Input
                    bind:inner={field}
                    type="text"
                    required
                    bind:value={label}
                />
            </FormGroup>
            {#if !instance}
                <div class="field mb-3">
                    <span class="field-label">Add a key by</span>
                    <Segmented
                        ariaLabel="Key source"
                        value={keySource}
                        onchange={changeKeySource}
                        options={[
                            { value: 'paste', label: 'Pasting a private key' },
                            {
                                value: 'reference',
                                label: 'Vault / OpenBao reference',
                            },
                        ]}
                    />
                </div>

                {#if keySource === 'paste'}
                    <FormGroup
                        floating
                        label="Private key (OpenSSH or PKCS#8 PEM, no passphrase)"
                    >
                        <Input
                            class="mono"
                            style="height: 15rem"
                            type="textarea"
                            required
                            placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                            bind:value={secretKey}
                        />
                    </FormGroup>
                {:else}
                    <div class="mb-3">
                        <SecretRefInput bind:value={secretKey} />
                    </div>
                {/if}
            {/if}
            <Input
                type="switch"
                label="Offer to targets by default if no specific key is selected"
                bind:checked={isDefault}
            />
        </ModalBody>
        <ModalFooter>
            <Button class="modal-button" color="secondary" on:click={_cancel}>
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
    .field {
        display: flex;
        flex-direction: column;
        gap: 6px;
    }

    .field-label {
        font: 500 13px var(--wg-sans);
    }
</style>
