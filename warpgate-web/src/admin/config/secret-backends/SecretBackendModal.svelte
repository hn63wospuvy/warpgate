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
    import type {
        BackendType,
        SecretBackend,
        SecretBackendAuth,
        SecretBackendRequest,
    } from 'admin/lib/api'
    import InfoBox from 'common/InfoBox.svelte'
    import Segmented from '../ui/Segmented.svelte'

    interface Props {
        isOpen: boolean
        instance?: SecretBackend
        save: (request: SecretBackendRequest) => void
    }

    let { isOpen = $bindable(true), instance, save }: Props = $props()

    let validated = $state(false)

    let name = $state('')
    let backendType: BackendType = $state('vault')
    let address = $state('')
    let namespace = $state('')
    let method: SecretBackendAuth['method'] = $state('Token')
    let mount = $state('')
    let token = $state('')
    let roleId = $state('')
    let secretId = $state('')
    let kubernetesRole = $state('')
    let tlsSkipVerify = $state(false)
    let allowedPaths = $state('')

    // Secrets are write-only: blank on edit keeps the stored value, which only
    // exists for the method the backend was saved with.
    const secretStored = $derived(instance?.auth.method === method)
    const secretPlaceholder = $derived(secretStored ? 'Unchanged' : '')

    function reset() {
        const auth = instance?.auth
        name = instance?.name ?? ''
        backendType = instance?.backendType ?? 'vault'
        address = instance?.address ?? ''
        namespace = instance?.namespace ?? ''
        method = auth?.method ?? 'Token'
        mount = (auth?.method === 'Token' ? undefined : auth?.mount) ?? ''
        token = ''
        roleId = auth?.method === 'AppRole' ? auth.roleId : ''
        secretId = ''
        kubernetesRole = auth?.method === 'Kubernetes' ? auth.role : ''
        tlsSkipVerify = instance?.tlsSkipVerify ?? false
        allowedPaths = instance?.allowedPaths.join('\n') ?? ''
    }

    function auth(): SecretBackendAuth {
        if (method === 'AppRole') {
            return { method, roleId, secretId, mount: mount || undefined }
        }
        if (method === 'Kubernetes') {
            return { method, role: kubernetesRole, mount: mount || undefined }
        }
        return { method: 'Token', token }
    }

    // Native validation gates submit, so this only runs with a valid form.
    function _save() {
        isOpen = false
        save({
            name,
            backendType,
            address,
            namespace: namespace || undefined,
            auth: auth(),
            tlsSkipVerify,
            allowedPaths: allowedPaths
                .split('\n')
                .map(p => p.trim())
                .filter(p => p),
        })
    }

    function _cancel() {
        isOpen = false
    }
</script>

<Modal toggle={_cancel} {isOpen} on:open={reset} class="wg-config">
    <ModalHeader toggle={_cancel}>
        {instance ? `Edit ${instance.name}` : 'Add a secret backend'}
    </ModalHeader>
    <Form
        {validated}
        on:submit={e => {
            _save()
            e.preventDefault()
        }}
    >
        <ModalBody>
            <div class="grid">
                <FormGroup floating label="Name" class="mb-0">
                    <Input
                        type="text"
                        class="mono"
                        required
                        pattern="[A-Za-z0-9._\-]+"
                        maxlength={64}
                        bind:value={name}
                    />
                </FormGroup>
                <div class="field">
                    <span class="field-label">Type</span>
                    <Segmented
                        ariaLabel="Backend type"
                        bind:value={backendType}
                        options={[
                            { value: 'vault', label: 'Vault' },
                            { value: 'openbao', label: 'OpenBao' },
                        ]}
                    />
                </div>
            </div>

            <div class="group">
                <FormGroup floating label="Address" class="mb-0">
                    <Input
                        type="url"
                        class="mono"
                        required
                        placeholder="https://vault.example.com:8200"
                        bind:value={address}
                    />
                </FormGroup>
                <Input
                    type="switch"
                    label="Skip TLS certificate verification"
                    bind:checked={tlsSkipVerify}
                />
            </div>

            <div class="group">
                <div class="field">
                    <span class="field-label">Authentication</span>
                    <Segmented
                        ariaLabel="Authentication method"
                        bind:value={method}
                        options={[
                            { value: 'Token', label: 'Token' },
                            { value: 'AppRole', label: 'AppRole' },
                            { value: 'Kubernetes', label: 'Kubernetes' },
                        ]}
                    />
                </div>
                {#if method === 'Token'}
                    <FormGroup floating label="Token" class="mb-0">
                        <Input
                            type="password"
                            autocomplete="off"
                            required={!secretStored}
                            placeholder={secretPlaceholder}
                            bind:value={token}
                        />
                    </FormGroup>
                {:else if method === 'AppRole'}
                    <div class="grid">
                        <FormGroup floating label="Role ID" class="mb-0">
                            <Input
                                type="text"
                                class="mono"
                                required
                                bind:value={roleId}
                            />
                        </FormGroup>
                        <FormGroup floating label="Secret ID" class="mb-0">
                            <Input
                                type="password"
                                autocomplete="off"
                                required={!secretStored}
                                placeholder={secretPlaceholder}
                                bind:value={secretId}
                            />
                        </FormGroup>
                    </div>
                    <FormGroup
                        floating
                        label="Auth mount (default: approle)"
                        class="mb-0"
                    >
                        <Input type="text" class="mono" bind:value={mount} />
                    </FormGroup>
                {:else}
                    <div class="grid">
                        <FormGroup floating label="Role" class="mb-0">
                            <Input
                                type="text"
                                class="mono"
                                required
                                bind:value={kubernetesRole}
                            />
                        </FormGroup>
                        <FormGroup
                            floating
                            label="Auth mount (default: kubernetes)"
                            class="mb-0"
                        >
                            <Input
                                type="text"
                                class="mono"
                                bind:value={mount}
                            />
                        </FormGroup>
                    </div>
                {/if}
            </div>

            <div class="group">
                <FormGroup floating label="Namespace (optional)" class="mb-0">
                    <Input type="text" class="mono" bind:value={namespace} />
                </FormGroup>

                <FormGroup
                    floating
                    label="Allowed path prefixes, one per line (empty: any)"
                    class="mb-0"
                >
                    <Input
                        type="textarea"
                        class="mono"
                        style="height: 5rem"
                        bind:value={allowedPaths}
                    />
                </FormGroup>
                <InfoBox class="">
                    Use <code>[mount]/[path]</code>
                    for KV secrets,
                    <code>[mount]/sign/[role]</code>
                    for SSH certificate signing.
                </InfoBox>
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
                Save
            </Button>
        </ModalFooter>
    </Form>
</Modal>

<style>
    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
        gap: 14px;
        align-items: start;
    }

    .group {
        display: flex;
        flex-direction: column;
        gap: 12px;
        margin-top: 16px;
        padding-top: 16px;
        border-top: 1px solid var(--wg-line);
    }

    .field {
        display: flex;
        flex-direction: column;
        gap: 6px;
        min-width: 0;
    }

    .field-label {
        font: 500 13px var(--wg-sans);
    }
</style>
