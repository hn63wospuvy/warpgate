<script lang="ts">
    import CollapsibleBlock from 'common/CollapsibleBlock.svelte'
    import type { TargetKind } from 'gateway/lib/api'
    import snarkdown from 'snarkdown'
    import { protocolInfo } from './protocolInfo'

    interface Props {
        kind: TargetKind
    }

    const { kind }: Props = $props()

    const markdown = $derived(protocolInfo[kind])
    const html = $derived(markdown ? snarkdown(markdown) : undefined)
</script>

{#if html}
    <div class="protocol-docs">
        <CollapsibleBlock
            label="Protocol requirements & supported features"
            persistKey="targetProtocolDocsOpen"
            defaultOpen={true}
        >
            <div class="protocol-info-body">{@html html}</div>
        </CollapsibleBlock>
    </div>
{/if}

<style lang="scss">
    .protocol-docs {
        padding: 14px 16px;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        font-size: 13px;

        > :global(button) {
            font: 600 13px var(--wg-sans);
            color: var(--wg-text);
            text-align: left;
        }
    }

    .protocol-info-body {
        margin-top: 12px;
        color: var(--wg-muted);
        line-height: 1.5;

        :global(h2) {
            font: 600 13px var(--wg-sans);
            color: var(--wg-text);
            margin: 14px 0 6px;
        }

        :global(h2:first-child) {
            margin-top: 0;
        }

        :global(p) {
            margin-bottom: 0.5rem;
        }

        :global(ul) {
            padding-left: 1rem;
            margin-bottom: 0.5rem;
        }
    }
</style>
