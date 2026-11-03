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

    import { SSHClientKeyKind } from 'admin/lib/api'
    import Segmented from './ui/Segmented.svelte'

    interface Props {
        isOpen: boolean
        save: (label: string, kind: SSHClientKeyKind) => void
    }

    let { isOpen = $bindable(true), save }: Props = $props()

    let field: HTMLInputElement | undefined = $state()
    let label = $state('')
    let kind = $state<SSHClientKeyKind>(SSHClientKeyKind.Ed25519)
    let validated = $state(false)

    function _save() {
        if (!label) {
            return
        }
        isOpen = false
        save(label, kind)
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
        label = ''
        kind = SSHClientKeyKind.Ed25519
        field?.focus()
    }}
>
    <ModalHeader toggle={_cancel}>Generate an SSH key</ModalHeader>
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
                    placeholder="e.g. default"
                    bind:value={label}
                />
            </FormGroup>
            <div class="field">
                <span class="field-label">Type</span>
                <Segmented
                    ariaLabel="Key type"
                    bind:value={kind}
                    options={[
                        { value: SSHClientKeyKind.Ed25519, label: 'Ed25519' },
                        { value: SSHClientKeyKind.Rsa, label: 'RSA' },
                    ]}
                />
            </div>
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
                Generate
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
