<script lang="ts">
    import { stringifyError } from 'common/errors'

    interface Props {
        save: (label: string, opensshPublicKey: string) => Promise<void>
        cancel: () => void
    }

    const { save, cancel }: Props = $props()

    const PK_REGEX = /^ssh-([\w-]+) [A-Za-z0-9+/=]+( (?<comment>[^ ]+))?$/

    let label = $state('')
    let key = $state('')
    let busy = $state(false)
    let error: string | undefined = $state()
    let labelField: HTMLInputElement | undefined = $state()

    $effect(() => {
        labelField?.focus()
    })

    // Pasting a key whose comment names the machine fills in the label
    function onPaste(e: ClipboardEvent) {
        const pasted = e.clipboardData?.getData('text')?.trim()
        const match = pasted ? PK_REGEX.exec(pasted) : null
        if (!label && match) {
            label = match.groups?.comment || ''
        }
    }

    async function submit(e: SubmitEvent) {
        e.preventDefault()
        if (!label || !key || busy) {
            return
        }
        // Keep only the algorithm and key; the comment is not part of it
        let opensshPublicKey = key.trim()
        if (opensshPublicKey.includes(' ')) {
            const parts = opensshPublicKey.split(/\s+/).filter(x => x)
            opensshPublicKey = `${parts[0]} ${parts[1]}`
        }
        busy = true
        error = undefined
        try {
            await save(label, opensshPublicKey)
            label = ''
            key = ''
        } catch (err) {
            error = await stringifyError(err)
        } finally {
            busy = false
        }
    }
</script>

<form class="key-form" onsubmit={submit}>
    <input
        bind:this={labelField}
        bind:value={label}
        class="form-control"
        placeholder="Label, e.g. Work laptop"
        aria-label="Label"
        required
    >
    <textarea
        bind:value={key}
        class="form-control key"
        placeholder="ssh-ed25519 AAAA… you@machine"
        aria-label="Public key in OpenSSH format"
        rows="3"
        spellcheck="false"
        required
        onpaste={onPaste}
    ></textarea>
    {#if error}
        <div class="feedback">{error}</div>
    {/if}
    <div class="buttons">
        <button
            type="submit"
            class="btn btn-primary"
            disabled={busy || !label || !key}
        >
            Save key
        </button>
        <button type="button" class="btn btn-ghost" onclick={cancel}>
            Cancel
        </button>
    </div>
</form>

<style lang="scss">
    .key-form {
        display: flex;
        flex-direction: column;
        gap: 10px;

        input {
            height: 40px;
        }
    }

    .key {
        font: 400 13px var(--wg-mono);
        resize: vertical;
    }

    .buttons {
        display: flex;
        gap: 8px;
    }

    .feedback {
        color: var(--wg-danger);
        font-size: 13px;
    }
</style>
