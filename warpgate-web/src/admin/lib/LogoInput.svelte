<script lang="ts">
    import { Image as ImageIcon, Upload } from '@lucide/svelte'
    import HelpText from 'admin/lib/HelpText.svelte'
    import { logoUrl, uuid } from 'common/helpers'

    const id = uuid()

    interface Props {
        etag?: string | null
        /**
         * Pending edit: undefined keeps the stored logo, null removes it and a
         * data URL replaces it.
         */
        value?: string | null
    }

    let { etag, value = $bindable() }: Props = $props()

    let error: string | undefined = $state()
    let input: HTMLInputElement | undefined = $state()

    const preview = $derived(
        value ?? (value === undefined && etag ? logoUrl(etag) : undefined),
    )

    async function load(file: File) {
        const dataUrl = await new Promise<string>((resolve, reject) => {
            const reader = new FileReader()
            reader.onload = () => resolve(reader.result as string)
            reader.onerror = () => reject(reader.error)
            reader.readAsDataURL(file)
        })
        if (
            !/^data:image\/(png|jpeg|gif|webp|svg\+xml);base64,/.test(dataUrl)
        ) {
            error = 'Unsupported image type'
        } else if (dataUrl.length > 4 * 1024 * 1024) {
            error = 'Image too large, keep it under 4 MB'
        } else {
            error = undefined
            value = dataUrl
        }
    }

    function remove() {
        value = null
        if (input) {
            input.value = ''
        }
    }
</script>

<div class="logo-input">
    <div class="preview">
        {#if preview}
            <img src={preview} alt="Logo">
        {:else}
            <span class="placeholder"
                ><ImageIcon size={16} />
                No image selected</span
            >
        {/if}
    </div>
    <input
        id="logoInput-{id}-input"
        bind:this={input}
        type="file"
        class="d-none"
        accept="image/png,image/jpeg,image/gif,image/webp,image/svg+xml"
        onchange={e => {
            const file = e.currentTarget.files?.[0]
            if (file) {
                load(file)
            }
        }}
    >
    <div class="buttons">
        <label class="btn btn-secondary" for="logoInput-{id}-input">
            <Upload size={16} />
            {#if preview}
                Change
            {:else}
                Choose
            {/if}
        </label>
        {#if preview}
            <button type="button" class="btn btn-danger" onclick={remove}>
                Clear
            </button>
        {/if}
    </div>
</div>
{#if error}
    <div class="error">{error}</div>
{/if}
<HelpText>
    Replaces the Warpgate logo in the header and on the login page. PNG, JPEG,
    GIF, WebP or SVG up to 4 MB.
</HelpText>

<style lang="scss">
    .logo-input {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 12px;
        padding: 12px;
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius);
        background: var(--wg-surface2);
    }

    .preview {
        flex: 1 1 160px;
        min-width: 0;
        display: flex;
        align-items: center;

        img {
            display: block;
            height: 32px;
            max-width: 100%;
            object-fit: contain;
            object-position: left center;
        }
    }

    .placeholder {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        color: var(--wg-muted);
        font-size: 14px;
    }

    .buttons {
        display: flex;
        gap: 8px;
        flex: none;
    }

    label.btn {
        margin: 0;
    }

    .error {
        margin-top: 8px;
        color: var(--wg-danger);
        font-size: 13px;
    }
</style>
