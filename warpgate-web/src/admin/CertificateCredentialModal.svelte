<script lang="ts">
    import { CircleCheck, Download, Info, TriangleAlert } from '@lucide/svelte'
    import {
        Button,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import type { IssuedCertificateCredential } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import CopyButton from 'common/CopyButton.svelte'
    import { downloadBlob } from 'common/helpers'
    import { saveCertificateKey } from 'gateway/lib/certificateStore'

    interface Props {
        isOpen: boolean
        username: string
        save: (
            label: string,
            publicKeyPem: string,
        ) => Promise<IssuedCertificateCredential>
        onClose?: () => void
        storeInBrowserByDefault?: boolean
    }

    let {
        isOpen = $bindable(false),
        username,
        save,
        onClose,
        storeInBrowserByDefault = false,
    }: Props = $props()

    let saving = $state(false)
    let privateKeyPem = $state('')
    let publicKeyPem = $state('')
    let label = $state('')
    let generatedCertificatePem = $state('')
    let generatedKubeConfig = $state('')
    let storeInBrowser = $state(false)

    $effect(() => {
        if (isOpen) {
            storeInBrowser = storeInBrowserByDefault
        }
    })

    async function generateKeyPair() {
        try {
            const keyPair = await crypto.subtle.generateKey(
                {
                    name: 'ECDSA',
                    namedCurve: 'P-384',
                },
                true,
                ['sign', 'verify'],
            )

            // Export private key as PKCS#8 PEM
            const privateKeyArrayBuffer = await crypto.subtle.exportKey(
                'pkcs8',
                keyPair.privateKey,
            )
            const privateKeyBase64 = btoa(
                String.fromCharCode(...new Uint8Array(privateKeyArrayBuffer)),
            )
            const privateKeyLines = privateKeyBase64.match(/.{1,64}/g) || []
            privateKeyPem = `-----BEGIN PRIVATE KEY-----\n${privateKeyLines.join('\n')}\n-----END PRIVATE KEY-----`

            // Export public key as SPKI PEM
            const publicKeyArrayBuffer = await crypto.subtle.exportKey(
                'spki',
                keyPair.publicKey,
            )
            const publicKeyBase64 = btoa(
                String.fromCharCode(...new Uint8Array(publicKeyArrayBuffer)),
            )
            const publicKeyLines = publicKeyBase64.match(/.{1,64}/g) || []
            publicKeyPem = `-----BEGIN PUBLIC KEY-----\n${publicKeyLines.join('\n')}\n-----END PUBLIC KEY-----`
        } catch (error) {
            console.error('Failed to generate key pair:', error)
            alert('Failed to generate key pair. Please try again.')
        }
    }

    async function _generate() {
        if (!label.trim()) {
            alert('Please provide a label')
            return
        }

        saving = true
        try {
            await generateKeyPair()

            if (!publicKeyPem) {
                throw new Error('Failed to generate key pair')
            }

            // Then submit public key to get certificate issued
            const result = await save(label.trim(), publicKeyPem)
            generatedCertificatePem = result.certificatePem

            if (storeInBrowser) {
                await saveCertificateKey({
                    credentialId: result.credential.id,
                    privateKeyPem,
                    certificatePem: result.certificatePem,
                })
            }

            generatedKubeConfig = `- name: ${username}\n  user:\n    client-certificate-data: ${btoa(generatedCertificatePem)}\n    client-key-data: ${btoa(privateKeyPem)}`

            if (storeInBrowser && storeInBrowserByDefault) {
                close()
                return
            }
        } catch (error) {
            console.error('Failed to generate certificate:', error)
            alert('Failed to generate certificate. Please try again.')
        } finally {
            saving = false
        }
    }

    function downloadPrivateKey() {
        if (!privateKeyPem) {
            return
        }
        const filename = label.trim()
            ? `${label.trim()}-private-key.pem`
            : 'private-key.pem'
        downloadBlob(privateKeyPem, filename)
    }

    function downloadCertificate() {
        if (!generatedCertificatePem) {
            return
        }
        const certLabel = label.trim() || 'certificate'
        const filename = `${certLabel}-certificate.pem`
        downloadBlob(generatedCertificatePem, filename)
    }

    function close() {
        isOpen = false
        privateKeyPem = ''
        publicKeyPem = ''
        label = ''
        generatedCertificatePem = ''
        storeInBrowser = false
        saving = false
        onClose?.()
    }
</script>

<Modal class="wg-config" {isOpen} toggle={close}>
    <ModalHeader toggle={close}>
        {generatedCertificatePem
            ? 'Certificate issued'
            : 'Issue a client certificate'}
    </ModalHeader>
    <ModalBody>
        {#if generatedCertificatePem}
            <div class="issued">
                <span class="issued-icon"><CircleCheck size={22} /></span>
                <div>Certificate has been issued.</div>
            </div>
            <div class="warning">
                <TriangleAlert size={16} />
                <div>
                    Download the private key and the certificate now. You won't
                    be able to access them later.
                </div>
            </div>
        {:else}
            <div class="fields">
                <div class="field">
                    <label class="form-label" for="cert-label-input">
                        Certificate label
                    </label>
                    <Input
                        id="cert-label-input"
                        placeholder="e.g. laptop kubectl"
                        bind:value={label}
                        disabled={saving}
                    />
                </div>

                <div class="hint">
                    <Info size={16} />
                    <div>
                        A private key will be generated locally in your browser.
                        You'll need to save it after the certificate is issued.
                    </div>
                </div>

                <div class="form-check form-switch m-0">
                    <input
                        class="form-check-input"
                        type="checkbox"
                        id="storeCertInBrowser"
                        bind:checked={storeInBrowser}
                    >
                    <label class="form-check-label" for="storeCertInBrowser">
                        Store certificate and private key in this browser for
                        kubeconfig generation
                    </label>
                </div>
            </div>
        {/if}
    </ModalBody>
    <ModalFooter>
        {#if !generatedCertificatePem}
            <Button
                type="button"
                color="secondary"
                on:click={close}
                class="modal-button"
            >
                Cancel
            </Button>
            <AsyncButton
                color="primary"
                class="modal-button"
                disabled={saving || !label.trim()}
                click={_generate}
            >
                Issue certificate
            </AsyncButton>
            {#if privateKeyPem}
                <Button
                    type="button"
                    color="secondary"
                    class="modal-button"
                    on:click={downloadPrivateKey}
                >
                    <Download size={15} />
                    Save private key
                </Button>
            {/if}
        {:else}
            <div class="result-actions">
                <Button
                    type="button"
                    color="primary"
                    on:click={downloadCertificate}
                >
                    <Download size={15} />
                    Save certificate
                </Button>
                {#if privateKeyPem}
                    <Button
                        type="button"
                        color="primary"
                        on:click={downloadPrivateKey}
                    >
                        <Download size={15} />
                        Save private key
                    </Button>
                {/if}
                {#if generatedKubeConfig}
                    <CopyButton
                        color="secondary"
                        class="d-flex align-items-center justify-content-center"
                        text={generatedKubeConfig}
                        label="Copy both as kubeconfig"
                    />
                {/if}
                <Button type="button" color="secondary" on:click={close}>
                    Done
                </Button>
            </div>
        {/if}
    </ModalFooter>
</Modal>

<style lang="scss">
    .fields {
        display: flex;
        flex-direction: column;
        gap: 14px;
    }

    .field {
        display: flex;
        flex-direction: column;
        gap: 6px;

        :global(.form-label) {
            margin: 0;
        }
    }

    .hint,
    .warning {
        display: flex;
        align-items: flex-start;
        gap: 8px;
        padding: 10px 12px;
        border-radius: var(--wg-radius);
        font-size: 13px;
        line-height: 1.45;

        :global(svg) {
            flex: none;
            margin-top: 1px;
        }
    }

    .hint {
        background: var(--wg-surface2);

        :global(svg) {
            color: var(--wg-muted);
        }
    }

    .warning {
        background: var(--wg-warn-soft);
        color: var(--wg-text);

        :global(svg) {
            color: var(--wg-warn);
        }
    }

    .issued {
        display: flex;
        align-items: center;
        gap: 10px;
        margin-bottom: 14px;
        font: 500 15px var(--wg-sans);
    }

    .issued-icon {
        display: grid;
        place-items: center;
        color: var(--wg-ok);
    }

    .result-actions {
        display: flex;
        flex-direction: column;
        gap: 8px;
        width: 100%;
    }
</style>
