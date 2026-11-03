<script lang="ts">
    import { Check, Copy } from '@lucide/svelte'
    import base32Encode from 'base32-encode'
    import { stringifyError } from 'common/errors'
    import copyTextToClipboard from 'copy-text-to-clipboard'
    import * as OTPAuth from 'otpauth'
    import QRCode from 'qrcode'

    interface Props {
        username: string
        /** Saves the confirmed secret; a rejection is shown inline */
        confirm: (secretKey: number[]) => Promise<void>
        cancel?: () => void
        confirmLabel?: string
    }

    const {
        username,
        confirm,
        cancel,
        confirmLabel = 'Confirm',
    }: Props = $props()

    const secretKey = Array.from(crypto.getRandomValues(new Uint8Array(32)))
    const secretBase32 = base32Encode(new Uint8Array(secretKey), 'RFC4648')

    const totp = $derived(
        new OTPAuth.TOTP({
            issuer: 'Warpgate',
            label: username,
            digits: 6,
            period: 30,
            algorithm: 'SHA1',
            secret: OTPAuth.Secret.fromBase32(secretBase32),
        }),
    )
    const totpUri = $derived(totp.toString())

    let qrDataUrl = $state('')
    let code = $state('')
    let busy = $state(false)
    let error: string | undefined = $state()
    let copied = $state(false)

    const codeComplete = $derived(/^\d{6}$/.test(code))
    const codeValid = $derived(
        codeComplete && totp.validate({ token: code, window: 1 }) !== null,
    )

    $effect(() => {
        QRCode.toDataURL(totpUri, { margin: 1, width: 296 }).then(
            url => (qrDataUrl = url),
            () => (qrDataUrl = ''),
        )
    })

    function copyUri() {
        copyTextToClipboard(totpUri)
        copied = true
        setTimeout(() => (copied = false), 2000)
    }

    async function submit(e: SubmitEvent) {
        e.preventDefault()
        if (!codeValid || busy) {
            return
        }
        busy = true
        error = undefined
        try {
            await confirm(secretKey)
        } catch (err) {
            error = await stringifyError(err)
        } finally {
            busy = false
        }
    }
</script>

<div class="otp-enroll">
    <div class="qr">
        {#if qrDataUrl}
            <img src={qrDataUrl} alt="Authenticator QR code">
        {/if}
    </div>
    <form class="steps" onsubmit={submit}>
        <div class="hint">
            Scan with your authenticator app (or password manager), then enter
            the code it shows to confirm.
        </div>
        <button type="button" class="copy-uri" onclick={copyUri}>
            {#if copied}
                <Check size={13} />
                Copied setup link
            {:else}
                <Copy size={13} />
                Can't scan? Copy the setup link
            {/if}
        </button>
        <div class="row-inline">
            <input
                class="form-control code"
                class:is-invalid={codeComplete && !codeValid}
                bind:value={code}
                aria-label="One-time password"
                placeholder="000000"
                maxlength="6"
                inputmode="numeric"
                autocomplete="one-time-code"
                required
            >
            <button
                type="submit"
                class="btn btn-primary"
                disabled={!codeValid || busy}
            >
                {confirmLabel}
            </button>
            {#if cancel}
                <button type="button" class="btn btn-ghost" onclick={cancel}>
                    Cancel
                </button>
            {/if}
        </div>
        {#if codeComplete && !codeValid}
            <div class="feedback">
                That code doesn't match. Try the next one.
            </div>
        {/if}
        {#if error}
            <div class="feedback">{error}</div>
        {/if}
    </form>
</div>

<style lang="scss">
    .otp-enroll {
        display: flex;
        flex-wrap: wrap;
        gap: 20px;
        align-items: center;
    }

    .qr {
        width: 148px;
        height: 148px;
        flex: none;
        border-radius: 12px;
        border: 1px solid var(--wg-line-strong);
        // The code itself must stay dark-on-light to scan reliably
        background: #fff;
        padding: 6px;
        display: grid;
        place-items: center;

        img {
            width: 100%;
            height: 100%;
            image-rendering: pixelated;
        }
    }

    .steps {
        flex: 1 1 240px;
        display: flex;
        flex-direction: column;
        gap: 10px;
        min-width: 0;
    }

    .hint {
        font-size: 14px;
        color: var(--wg-muted);
        line-height: 1.5;
    }

    .copy-uri {
        align-self: flex-start;
        display: inline-flex;
        align-items: center;
        gap: 6px;
        background: none;
        border: 0;
        padding: 0;
        color: var(--wg-accent-strong);
        font: 500 13px var(--wg-sans);
        cursor: pointer;
    }

    .row-inline {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
    }

    .code {
        width: 140px;
        height: 40px;
        font: 500 16px var(--wg-mono);
        letter-spacing: 0.3em;
    }

    .feedback {
        color: var(--wg-danger);
        font-size: 13px;
    }
</style>
