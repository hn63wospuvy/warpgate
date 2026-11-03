<script lang="ts">
    import { FormGroup, Input } from '@sveltestrap/sveltestrap'
    import Segmented from 'admin/config/ui/Segmented.svelte'
    import type {
        TargetOptionsTargetMySqlOptions,
        TargetOptionsTargetPostgresOptions,
    } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import { adminPermissions } from 'admin/lib/store'
    import SecretRefInput from 'common/SecretRefInput.svelte'
    import { serverInfo } from 'gateway/lib/store'
    import TlsConfiguration from '../../../TlsConfiguration.svelte'
    import FieldGrid from '../FieldGrid.svelte'

    interface Props {
        id: string
        name: string
        options:
            | TargetOptionsTargetMySqlOptions
            | TargetOptionsTargetPostgresOptions
    }

    const { id, name, options }: Props = $props()

    type AuthKind = (typeof options)['auth']['kind']

    const authKinds = $derived([
        { value: 'Password' as AuthKind, label: 'Password' },
        ...($serverInfo?.runningOnEc2 || options.auth?.kind === 'IamRole'
            ? [{ value: 'IamRole' as AuthKind, label: 'IAM role' }]
            : []),
    ])
</script>

<Section id="connection" title="Connection">
    <FieldGrid>
        <FormGroup floating label="Host" class="wide">
            <input class="form-control mono" bind:value={options.host}>
        </FormGroup>
        <FormGroup floating label="Port">
            <input
                class="form-control mono"
                type="number"
                bind:value={options.port}
                min="1"
                max="65535"
                step="1"
            >
        </FormGroup>
        <FormGroup floating label="Username">
            <input class="form-control mono" bind:value={options.username}>
        </FormGroup>
    </FieldGrid>

    <TlsConfiguration bind:value={options.tls} class="mb-0" />
</Section>

{#if options.auth}
    <Section id="authentication" title="Authentication to target">
        {#if authKinds.length > 1}
            <Segmented
                options={authKinds}
                bind:value={options.auth.kind}
                ariaLabel="Authentication method"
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
    </Section>
{/if}

<Section id="web-console" title="Web SQL console">
    <Input
        class="mb-0"
        type="switch"
        label="Production database: ask for confirmation before running statements that change data"
        bind:checked={options.production}
    />
</Section>

<style>
    .narrow {
        max-width: 480px;
    }
</style>
