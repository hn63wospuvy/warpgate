<script lang="ts">
    import { FormGroup } from '@sveltestrap/sveltestrap'
    import Segmented from 'admin/config/ui/Segmented.svelte'
    import type { TargetOptionsTargetKubernetesOptions } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import { adminPermissions } from 'admin/lib/store'
    import SecretRefInput from 'common/SecretRefInput.svelte'
    import { serverInfo } from 'gateway/lib/store'
    import TlsConfiguration from '../../../TlsConfiguration.svelte'

    interface Props {
        id: string
        name: string
        options: TargetOptionsTargetKubernetesOptions
    }

    const { id, name, options }: Props = $props()

    type AuthKind = TargetOptionsTargetKubernetesOptions['auth']['kind']

    const authKinds = $derived([
        { value: 'Certificate' as AuthKind, label: 'Certificate' },
        { value: 'Token' as AuthKind, label: 'Token' },
        ...($serverInfo?.runningOnEc2 || options.auth.kind === 'IamRole'
            ? [{ value: 'IamRole' as AuthKind, label: 'IAM role' }]
            : []),
    ])
</script>

<Section id="connection" title="Connection">
    <FormGroup floating label="Cluster URL" class="mb-0">
        <input
            class="form-control mono"
            bind:value={options.clusterUrl}
            placeholder="https://kubernetes.example.com:6443"
        >
    </FormGroup>

    <TlsConfiguration bind:value={options.tls} class="mb-0" />
</Section>

<Section id="authentication" title="Authentication to target">
    <Segmented
        options={authKinds}
        bind:value={options.auth.kind}
        ariaLabel="Authentication method"
    />

    {#if options.auth.kind === 'Certificate'}
        <FormGroup floating label="Client certificate" class="mb-0">
            <textarea
                class="form-control mono"
                style="height: 14rem;"
                bind:value={options.auth.certificate}
                placeholder="-----BEGIN CERTIFICATE-----"
            ></textarea>
        </FormGroup>
        <FormGroup floating label="Client private key" class="mb-0">
            <textarea
                class="form-control mono"
                style="height: 10rem;"
                bind:value={options.auth.privateKey}
                placeholder="-----BEGIN RSA PRIVATE KEY-----"
            ></textarea>
        </FormGroup>
    {/if}

    {#if options.auth.kind === 'Token'}
        <div class="narrow">
            <SecretRefInput
                bind:value={options.auth.token}
                inlineLabel="Bearer token"
                disabled={!$adminPermissions.targetsEdit}
                intendedUsage={{
                    kind: 'Target',
                    id,
                    name,
                }}
            />
        </div>
    {/if}
</Section>

<style>
    .narrow {
        max-width: 480px;
    }

    textarea.mono {
        font-size: 12.5px;
    }
</style>
