<script lang="ts">
    import { FormGroup } from '@sveltestrap/sveltestrap'
    import Segmented from 'admin/config/ui/Segmented.svelte'
    import type { TargetOptionsTargetVncOptions } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import SecretRefInput from 'common/SecretRefInput.svelte'
    import FieldGrid from '../FieldGrid.svelte'

    interface Props {
        id: string
        name: string
        options: TargetOptionsTargetVncOptions
    }

    let { id, name, options = $bindable() }: Props = $props()

    function setAuthKind(kind: 'None' | 'Password') {
        if (kind === options.auth.kind) {
            return
        }
        if (kind === 'Password') {
            options.auth = { kind: 'Password', password: '' }
        } else {
            options.auth = { kind: 'None' }
        }
    }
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
    </FieldGrid>
</Section>

<Section id="authentication" title="Authentication to target">
    <Segmented
        options={[
            { value: 'None' as const, label: 'None' },
            { value: 'Password' as const, label: 'Password' },
        ]}
        value={options.auth.kind}
        onchange={setAuthKind}
        ariaLabel="Authentication method"
    />

    {#if options.auth.kind === 'Password'}
        <div class="narrow">
            <SecretRefInput
                bind:value={options.auth.password}
                inlineLabel="Password"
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
</style>
