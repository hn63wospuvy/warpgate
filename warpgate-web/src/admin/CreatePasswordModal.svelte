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
    import { ResponseError as AdminApiResponseError } from 'admin/lib/api'
    import {
        ResponseError as GatewayApiResponseError,
        PasswordPolicyViolation,
    } from 'gateway/lib/api'

    interface Props {
        isOpen: boolean
        create: (password: string) => Promise<void> | void
    }

    let { isOpen = $bindable(true), create }: Props = $props()
    let password = $state('')
    let policyViolations = $state<PasswordPolicyViolation[]>([])
    let field: HTMLInputElement | undefined = $state()
    let validated = $state(false)

    async function _save() {
        if (!password) {
            return
        }
        try {
            await create(password)
            policyViolations = []
            password = ''
            isOpen = false
        } catch (e) {
            if (
                (e instanceof AdminApiResponseError ||
                    e instanceof GatewayApiResponseError) &&
                e.response.status === 422
            ) {
                policyViolations = await e.response.json()
            }
        }
    }

    function _cancel() {
        isOpen = false
        password = ''
    }
</script>

<Modal
    class="wg-config"
    toggle={_cancel}
    {isOpen}
    on:open={() => field?.focus()}
>
    <ModalHeader toggle={_cancel}>Set a password</ModalHeader>
    <Form
        {validated}
        on:submit={e => {
            _save()
            e.preventDefault()
        }}
    >
        <ModalBody>
            <div class="field">
                <label class="form-label" for="new-password-input">
                    New password
                </label>
                <Input
                    id="new-password-input"
                    bind:inner={field}
                    type="password"
                    placeholder="New password"
                    required
                    autocomplete="new-password"
                    bind:value={password}
                />
            </div>
            {#if policyViolations.length}
                <Alert color="danger" class="mt-3 mb-0">
                    Password must meet the following requirements:
                    <ul class="m-0">
                        {#each policyViolations as violation (violation)}
                            <li>
                                {#if violation ===
                                    PasswordPolicyViolation.MissingDigit}
                                    Must contain a digit
                                {:else if violation ===
                                    PasswordPolicyViolation.MissingLowercase}
                                    Must contain a lowercase letter
                                {:else if violation ===
                                    PasswordPolicyViolation.MissingUppercase}
                                    Must contain an uppercase letter
                                {:else if violation ===
                                    PasswordPolicyViolation.MissingSpecial}
                                    Must contain a special character
                                {:else if violation ===
                                    PasswordPolicyViolation.TooShort}
                                    Must be longer
                                {/if}
                            </li>
                        {/each}
                    </ul>
                </Alert>
            {/if}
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
                class="modal-button"
                color="primary"
                on:click={() => (validated = true)}
            >
                Set password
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

    .field :global(.form-label) {
        margin: 0;
    }
</style>
