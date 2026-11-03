<script lang="ts">
    import { FormGroup, Input } from '@sveltestrap/sveltestrap'
    import {
        RdpTargetCompression,
        RdpTlsSecurity,
        type TargetOptionsTargetRdpOptions,
    } from 'admin/lib/api'
    import HelpText from 'admin/lib/HelpText.svelte'
    import Section from 'admin/lib/Section.svelte'
    import SecretRefInput from 'common/SecretRefInput.svelte'
    import FieldGrid from '../FieldGrid.svelte'

    interface Props {
        id: string
        name: string
        options: TargetOptionsTargetRdpOptions
    }

    let { id, name, options = $bindable() }: Props = $props()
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
    <FieldGrid>
        <FormGroup floating label="Username">
            <input class="form-control mono" bind:value={options.username}>
        </FormGroup>
        <FormGroup floating label="Domain (optional)">
            <input class="form-control mono" bind:value={options.domain}>
        </FormGroup>
    </FieldGrid>

    <div>
        <FormGroup floating label="Kerberos KDC URL (optional)" class="mb-0">
            <input
                class="form-control mono"
                bind:value={options.kdcUrl}
                placeholder="tcp://dc.example.com:88"
                pattern="(tcp|udp|https?)://.+"
                maxlength="2048"
            >
        </FormGroup>
        <HelpText class="mb-0">
            Enables Kerberos authentication (required for Protected Users).
            <code>tcp://</code>, <code>udp://</code> or a KDC proxy
            <code>https://</code>
            URL. Kerberos authentication requires that you use a DNS name for
            the target address.
        </HelpText>
    </div>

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

    <div>
        <Input
            type="switch"
            label="Interactive logon"
            bind:checked={options.interactiveLogon}
        />
        <HelpText class="mb-0">
            Shows the target's sign-in screen instead of logging on
            automatically. The credentials above are still used for
            network-level authentication.
        </HelpText>
    </div>
</Section>

<Section id="rdp-tls" title="TLS">
    <FormGroup floating label="Security level" class="mb-0">
        <Input type="select" bind:value={options.tlsSecurity}>
            <option value={RdpTlsSecurity.Tls12}>
                Windows 2016 / 10+ (TLS 1.2)
            </option>
            <option value={RdpTlsSecurity.Tls12WithLegacyCiphers}>
                Windows 2012 / 8+ (TLS 1.2 with legacy ciphers)
            </option>
            <option value={RdpTlsSecurity.Tls10Unsafe}>
                Windows 2008 R2 or older (TLS 1.0 with unsafe ciphers)
            </option>
        </Input>
    </FormGroup>

    <div>
        <Input
            type="switch"
            label="Verify certificate"
            bind:checked={options.verifyTls}
        />
        <HelpText class="mb-0">
            Typically, RDP servers use self-signed certificates, so this is off
            by default.
        </HelpText>
    </div>
</Section>

<Section id="rdp-quality" title="Quality">
    <div>
        <FormGroup
            floating
            label="Compression between Warpgate and target"
            class="mb-0"
        >
            <Input type="select" bind:value={options.compression}>
                <option value={RdpTargetCompression.Lossless}>Lossless</option>
                <option value={RdpTargetCompression.Remotefx}>RemoteFX</option>
                <option value={RdpTargetCompression.GraphicsPipeline}>
                    Graphics pipeline (experimental)
                </option>
            </Input>
        </FormGroup>
        <HelpText class="mb-0">
            If Warpgate and the RDP server are in the same network, lossless
            compression will significantly improve image quality, even if the
            client is connecting remotely. GNOME Remote Desktop and KDE KRDP
            require the graphics pipeline.
        </HelpText>
    </div>
</Section>

<style>
    .narrow {
        max-width: 480px;
    }
</style>
