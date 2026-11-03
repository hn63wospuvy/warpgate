<script lang="ts">
    import {
        Button,
        Form,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'

    import type { ExistingPublicKeyCredential } from './lib/api'

    interface Props {
        isOpen: boolean
        instance?: ExistingPublicKeyCredential
        save: (label: string, opensshPublicKey: string) => void
    }

    let { isOpen = $bindable(true), instance, save }: Props = $props()

    let field: HTMLInputElement | undefined = $state()
    let label: string = $state('')
    let opensshPublicKey: string = $state('')
    let validated = $state(false)

    const PK_REGEX = /^ssh-([\w-]+) [A-Za-z0-9+/=]+( (?<comment>[^ ]+))?$/

    function _save() {
        if (!opensshPublicKey || !label) {
            return
        }
        if (opensshPublicKey.includes(' ')) {
            const parts = opensshPublicKey.split(' ').filter(x => x)
            opensshPublicKey = `${parts[0]} ${parts[1]}`
        }
        isOpen = false
        save(label, opensshPublicKey)
    }

    function _cancel() {
        isOpen = false
    }

    $effect(() =>
        field?.addEventListener('paste', e => {
            const clipboardData = e.clipboardData
            if (clipboardData) {
                const newValue = clipboardData.getData('text')
                onPublicKeyPaste(newValue)
            }
        }),
    )

    function onPublicKeyPaste(newValue: string) {
        const match = PK_REGEX.exec(newValue)
        if (!label && match) {
            label = match.groups?.comment || ''
        }
    }
</script>

<Modal
    class="wg-config"
    toggle={_cancel}
    {isOpen}
    on:open={() => {
        if (instance) {
            label = instance.label
            opensshPublicKey = instance.opensshPublicKey
        }
        field?.focus()
    }}
>
    <ModalHeader toggle={_cancel}>
        {instance ? 'Edit public key' : 'Add a public key'}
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
                    <label class="form-label" for="pk-label-input">Label</label>
                    <Input
                        id="pk-label-input"
                        bind:inner={field}
                        type="text"
                        required
                        placeholder="e.g. laptop"
                        bind:value={label}
                    />
                </div>
                <div class="field">
                    <label class="form-label" for="pk-key-input">
                        Public key in OpenSSH format
                    </label>
                    <Input
                        id="pk-key-input"
                        class="key-input"
                        bind:inner={field}
                        type="textarea"
                        required
                        placeholder="ssh-ed25519 AAAA… user@host"
                        bind:value={opensshPublicKey}
                    />
                </div>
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

    .field :global(.key-input) {
        height: 12rem;
        font: 400 12.5px / 1.5 var(--wg-mono);
        word-break: break-all;
    }
</style>
