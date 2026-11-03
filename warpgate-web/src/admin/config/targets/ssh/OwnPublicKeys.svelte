<script lang="ts">
    import { Copy } from '@lucide/svelte'
    import type { SSHClientKey } from 'admin/lib/api'
    import { showToast } from 'common/ui/toast'
    import copyTextToClipboard from 'copy-text-to-clipboard'

    interface Props {
        keys: SSHClientKey[]
        /** The key chosen for this target; undefined means "default keys" */
        keyId?: string
    }

    const { keys, keyId }: Props = $props()

    const shown = $derived.by(() => {
        if (keyId) {
            return keys.filter(k => k.id === keyId)
        }
        const defaults = keys.filter(k => k.isDefault)
        return defaults.length ? defaults : keys
    })

    function copy(key: SSHClientKey) {
        copyTextToClipboard(key.publicKey)
        showToast('Public key copied')
    }
</script>

{#if shown.length}
    <div class="hint">
        Add Warpgate's public key to <code>~/.ssh/authorized_keys</code> on the
        target.
    </div>
    <div class="keys">
        {#each shown as key (key.id)}
            <div class="key-row" title={key.label}>
                <code>{key.publicKey}</code>
                <button
                    type="button"
                    class="btn btn-secondary btn-sm"
                    onclick={() => copy(key)}
                >
                    <Copy size={14} />
                    Copy
                </button>
            </div>
        {/each}
    </div>
{/if}

<style lang="scss">
    .hint {
        font-size: 14px;
        color: var(--wg-muted);
        line-height: 1.5;

        code {
            color: var(--wg-text);
        }
    }

    .keys {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }

    .key-row {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 10px 12px;
        background: var(--wg-surface2);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius);
        min-width: 0;

        code {
            flex: 1;
            min-width: 0;
            padding: 0;
            background: none;
            font: 400 12.5px var(--wg-mono);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .btn {
            flex: none;
        }
    }
</style>
