<script lang="ts">
    import { ExternalLink } from '@lucide/svelte'
    import { FormGroup, Input } from '@sveltestrap/sveltestrap'
    import Segmented from 'admin/config/ui/Segmented.svelte'
    import {
        api,
        type SSHClientKey,
        type Target,
        type TargetOptionsTargetSSHOptions,
    } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import { adminPermissions } from 'admin/lib/store'
    import SecretRefInput, {
        loadSecretBackends,
    } from 'common/SecretRefInput.svelte'
    import { TargetKind } from 'gateway/lib/api'
    import { serverInfo } from 'gateway/lib/store'
    import { untrack } from 'svelte'
    import FieldGrid from '../FieldGrid.svelte'
    import CertificateOptions from './CertificateOptions.svelte'
    import TargetSshHostKeyChecker from './KeyChecker.svelte'
    import OwnPublicKeys from './OwnPublicKeys.svelte'

    interface Props {
        id: string
        name: string
        options: TargetOptionsTargetSSHOptions
    }

    let { id, name, options }: Props = $props()

    let hostKeyCheckInvalidated = $state(false)
    let sshTargets = $state<Target[]>([])
    let clientKeys = $state<SSHClientKey[]>([])
    let keyChecker: TargetSshHostKeyChecker | undefined = $state()

    /** Runs the host key check (which connects to the target), if possible */
    export function checkHostKey(): Promise<void> | undefined {
        return keyChecker?.check()
    }

    /** False when unsaved host/port edits make a check meaningless */
    export function canCheckHostKey(): boolean {
        return !!keyChecker && !hostKeyCheckInvalidated
    }

    api.getSshOwnKeys().then(keys => {
        clientKeys = keys
    })

    let hasSecretBackends = $state(false)
    loadSecretBackends().then(backends => {
        hasSecretBackends = backends.length > 0
    })

    $effect(() => {
        options // run effect when options get reassigned after saving
        hostKeyCheckInvalidated = false
    })

    api.getTargets().then(targets => {
        sshTargets = targets.filter(
            t => t.options.kind === TargetKind.Ssh && t.id !== id,
        )
    })

    // svelte-ignore state_referenced_locally
    let jumpHostSelectValue = $state(options.jumpHost ?? '')

    $effect(() => {
        const val = jumpHostSelectValue
        untrack(() => {
            options.jumpHost = val || undefined
        })
    })

    // Re-sync from options when the prop is reassigned (e.g. after save)
    $effect(() => {
        const jumpHost = options.jumpHost
        untrack(() => {
            jumpHostSelectValue = jumpHost ?? ''
        })
    })

    // svelte-ignore state_referenced_locally
    let clientKeySelectValue = $state(
        options.auth.kind === 'PublicKey' ? (options.auth.keyId ?? '') : '',
    )

    $effect(() => {
        const val = clientKeySelectValue
        untrack(() => {
            if (options.auth.kind === 'PublicKey') {
                options.auth.keyId = val || undefined
            }
        })
    })

    $effect(() => {
        const keyId =
            options.auth.kind === 'PublicKey' ? options.auth.keyId : undefined
        untrack(() => {
            clientKeySelectValue = keyId ?? ''
        })
    })

    type AuthKind = TargetOptionsTargetSSHOptions['auth']['kind']

    const authKinds = $derived([
        { value: 'PublicKey' as AuthKind, label: 'Public key' },
        { value: 'Password' as AuthKind, label: 'Password' },
        ...(hasSecretBackends || options.auth.kind === 'Certificate'
            ? [{ value: 'Certificate' as AuthKind, label: 'Certificate' }]
            : []),
        ...($serverInfo?.runningOnEc2 || options.auth.kind === 'IamRole'
            ? [{ value: 'IamRole' as AuthKind, label: 'IAM role' }]
            : []),
    ])
</script>

<Section id="connection" title="Connection">
    <FieldGrid>
        <FormGroup floating label="Host" class="wide">
            <input
                class="form-control mono"
                bind:value={options.host}
                onchange={() => (hostKeyCheckInvalidated = true)}
            >
        </FormGroup>
        <FormGroup floating label="Port">
            <input
                class="form-control mono"
                type="number"
                bind:value={options.port}
                min="1"
                max="65535"
                step="1"
                onchange={() => (hostKeyCheckInvalidated = true)}
            >
        </FormGroup>
        <FormGroup floating label="Username">
            <input
                class="form-control mono"
                placeholder="Signed-in user's name"
                bind:value={options.username}
            >
        </FormGroup>
        {#if sshTargets.length}
            <FormGroup floating label="Jump host" class="wide">
                <select class="form-control" bind:value={jumpHostSelectValue}>
                    <option value="">Direct connection</option>
                    {#each sshTargets as target (target.id)}
                        <option value={target.id}>{target.name}</option>
                    {/each}
                </select>
            </FormGroup>
        {/if}
    </FieldGrid>

    {#if $adminPermissions.targetsEdit}
        <div class="host-key">
            <div class="wg-section-label">Host key</div>
            {#if !hostKeyCheckInvalidated}
                <TargetSshHostKeyChecker
                    bind:this={keyChecker}
                    {id}
                    {options}
                />
            {:else}
                <div class="muted-note">
                    Save changes to see the host key validation status
                </div>
            {/if}
        </div>
    {/if}

    <Input
        class="mb-0"
        type="switch"
        label="Allow insecure SSH algorithms (e.g. for older network devices)"
        bind:checked={options.allowInsecureAlgos}
    />
</Section>

<Section id="authentication" title="Authentication to target">
    <Segmented
        options={authKinds}
        bind:value={options.auth.kind}
        ariaLabel="Authentication method"
    />

    {#if options.auth.kind === 'PublicKey'}
        <div class="key-select">
            <FormGroup floating label="Key" class="flex-grow-1 mb-0">
                <select class="form-control" bind:value={clientKeySelectValue}>
                    <option value="">Use default keys</option>
                    {#each clientKeys as key (key.id)}
                        <option value={key.id}>
                            {key.label}
                            ({key.kind}){key.isDefault ? ' — default' : ''}
                        </option>
                    {/each}
                </select>
            </FormGroup>
            <a
                class="btn btn-secondary btn-icon"
                href="/@warpgate/admin#/config/ssh"
                target="_blank"
                title="Manage Warpgate's SSH keys"
                aria-label="Manage Warpgate's SSH keys"
            >
                <ExternalLink size={16} />
            </a>
        </div>
        <OwnPublicKeys
            keys={clientKeys}
            keyId={clientKeySelectValue || undefined}
        />
    {/if}

    {#if options.auth.kind === 'Password'}
        <div class="narrow">
            <SecretRefInput
                bind:value={options.auth.password}
                inlineLabel="Password"
                disabled={!$adminPermissions.targetsEdit}
                intendedUsage={{
                    kind: 'Target',
                    id,
                    name,
                }}
            />
        </div>
    {/if}

    {#if options.auth.kind === 'Certificate'}
        <CertificateOptions bind:auth={options.auth} />
    {/if}
</Section>

<style lang="scss">
    .host-key {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }

    .muted-note {
        font-size: 14px;
        color: var(--wg-muted);
    }

    .key-select {
        display: flex;
        align-items: flex-end;
        gap: 8px;

        .btn {
            height: 40px;
            flex: none;
        }
    }

    .narrow {
        max-width: 480px;
    }
</style>
