<script lang="ts">
    import { Check, Copy } from '@lucide/svelte'
    import { showToast } from 'common/ui/toast'
    import copyTextToClipboard from 'copy-text-to-clipboard'

    interface Props {
        label?: string
        value: string
        /** Long or multi-line content (configs, secrets) wraps instead of scrolling */
        multiline?: boolean
        hint?: string
        class?: string
    }

    const {
        label,
        value,
        multiline = false,
        hint,
        class: className = '',
    }: Props = $props()

    let copied = $state(false)

    function copy() {
        copyTextToClipboard(value)
        copied = true
        showToast(label ? `${label} copied` : 'Copied to clipboard')
        setTimeout(() => (copied = false), 1600)
    }
</script>

<div class="command {className}">
    {#if label}
        <div class="label">{label}</div>
    {/if}
    <div class="box" class:multiline>
        {#if multiline}
            <pre>{value}</pre>
        {:else}
            <code>{value}</code>
        {/if}
        <button
            type="button"
            class="copy"
            onclick={copy}
            aria-label={label ? `Copy ${label}` : 'Copy'}
        >
            {#if copied}
                <Check size={13} />
            {:else}
                <Copy size={13} />
            {/if}
            Copy
        </button>
    </div>
    {#if hint}
        <div class="hint">{hint}</div>
    {/if}
</div>

<style lang="scss">
    .command {
        display: flex;
        flex-direction: column;
        gap: 8px;
        min-width: 0;
    }

    .label {
        font: 600 13px var(--wg-sans);
    }

    .box {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 10px 10px 14px;
        background: var(--wg-term-bg);
        border-radius: 10px;
        min-width: 0;

        &.multiline {
            align-items: flex-start;
        }
    }

    code,
    pre {
        flex: 1;
        min-width: 0;
        margin: 0;
        padding: 0;
        background: none;
        border-radius: 0;
        font: 400 13px / 1.5 var(--wg-mono);
        color: var(--wg-term-fg);
    }

    code {
        overflow-x: auto;
        white-space: nowrap;
        scrollbar-width: thin;
    }

    pre {
        max-height: 260px;
        overflow: auto;
        white-space: pre-wrap;
        overflow-wrap: anywhere;
    }

    .copy {
        flex: none;
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 32px;
        padding: 0 10px;
        border-radius: 8px;
        border: 0;
        background: rgba(255, 255, 255, 0.1);
        color: var(--wg-term-fg);
        font: 500 12px var(--wg-sans);
        cursor: pointer;

        &:hover {
            background: rgba(255, 255, 255, 0.18);
        }
    }

    .hint {
        font-size: 13px;
        color: var(--wg-muted);
        line-height: 1.5;
    }
</style>
