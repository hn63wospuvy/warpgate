<!--
    Wraps an ItemList (or any `.list-group`) and gives it the design's list look:
    one rounded surface with hairline-separated rows (`padding: 14px 18px`).

    Row building blocks available to children:
      .row-lead     icon/avatar + text column, grows (flex: 1 1 240px)
      .row-text     text column inside .row-lead
      .row-title    600 15px title (add .mono for hostnames/ids)
      .row-sub      muted 12px mono subtitle
      .row-desc     muted 13px sans subtitle
      .row-chips    wrapping chip area (flex: 1 1 160px)
      .row-meta     muted 13px text block (flex: 0 1 160px)
      .row-tile     36px rounded icon tile
      .row-end      right-aligned trailing area (chevron, buttons)
-->
<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        class?: string
        children: Snippet
    }

    const { class: className = '', children }: Props = $props()
</script>

<div class="wg-list {className}">{@render children()}</div>

<style lang="scss">
    .wg-list {
        display: flex;
        flex-direction: column;
        min-width: 0;

        // ItemList's search row
        & > :global(.d-flex.align-items-center.mb-2) {
            gap: 8px;
            margin-bottom: 12px !important;
        }

        & > :global(.d-flex > input.form-control) {
            height: 42px;
        }

        :global(.list-group) {
            --bs-list-group-bg: var(--wg-surface);
            background: var(--wg-surface);
            border: 1px solid var(--wg-line);
            border-radius: var(--wg-radius-lg);
            overflow: hidden;
            margin-bottom: 1rem !important;
        }

        :global(.list-group-item) {
            display: flex;
            flex-wrap: wrap;
            align-items: center;
            gap: 10px 20px;
            padding: 14px 18px;
            background: transparent;
            border-color: var(--wg-line);
            color: var(--wg-text);
            text-decoration: none;
            min-width: 0;
        }

        :global(a.list-group-item:hover),
        :global(.list-group-item-action:hover) {
            background: var(--wg-surface2);
        }

        :global(.row-lead) {
            display: flex;
            align-items: center;
            gap: 12px;
            flex: 1 1 240px;
            min-width: 0;
        }

        :global(.row-text) {
            min-width: 0;
            display: flex;
            flex-direction: column;
            gap: 1px;
        }

        :global(.row-title) {
            font: 600 15px var(--wg-sans);
            overflow-wrap: anywhere;
        }

        :global(.row-title.mono) {
            font: 600 14px var(--wg-mono);
        }

        :global(.row-sub) {
            font: 400 12px var(--wg-mono);
            color: var(--wg-muted);
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }

        :global(.row-desc) {
            font-size: 13px;
            color: var(--wg-muted);
            line-height: 1.4;
        }

        :global(.row-chips) {
            display: flex;
            gap: 6px;
            flex-wrap: wrap;
            flex: 1 1 160px;
            min-width: 0;
        }

        :global(.row-meta) {
            font-size: 13px;
            color: var(--wg-muted);
            flex: 0 1 160px;
            min-width: 0;
        }

        :global(.row-tile) {
            width: 36px;
            height: 36px;
            border-radius: 10px;
            background: var(--wg-surface2);
            color: var(--wg-muted);
            display: grid;
            place-items: center;
            flex: none;
        }

        :global(.row-end) {
            display: flex;
            align-items: center;
            gap: 8px;
            margin-left: auto;
            flex: none;
            color: var(--wg-muted);
        }
    }
</style>
