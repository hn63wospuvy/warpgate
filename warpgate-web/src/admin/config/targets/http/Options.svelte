<script lang="ts">
    import { FormGroup } from '@sveltestrap/sveltestrap'
    import type { TargetOptionsTargetHTTPOptions } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import { serverInfo } from 'gateway/lib/store'
    import TlsConfiguration from '../../../TlsConfiguration.svelte'
    import HttpHeadersEditor from './HeadersEditor.svelte'

    interface Props {
        options: TargetOptionsTargetHTTPOptions
    }

    const { options }: Props = $props()
</script>

<Section id="connection" title="Connection">
    <FormGroup floating label="Target URL" class="mb-0">
        <input
            class="form-control mono"
            placeholder="http://192.168.0.1:8080"
            bind:value={options.url}
        >
    </FormGroup>

    <TlsConfiguration bind:value={options.tls} class="mb-0" />

    {#if $serverInfo?.externalHost}
        <FormGroup floating label="Bind to a domain" class="mb-0">
            <input
                class="form-control mono"
                type="text"
                placeholder={`foo.${$serverInfo.externalHost}`}
                bind:value={options.externalHost}
            >
        </FormGroup>
    {/if}
</Section>

<Section id="headers" title="Additional headers">
    <HttpHeadersEditor bind:value={options.headers} />
</Section>
