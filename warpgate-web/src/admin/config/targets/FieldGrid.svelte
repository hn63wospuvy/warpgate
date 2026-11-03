<!--
    Responsive grid of form fields (design: `repeat(auto-fit, minmax(160px, 1fr))`).
    Give a child the `wide` class to make it span two columns on wider screens.
-->
<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        /** Minimum column width in px */
        min?: number
        children: Snippet
    }

    const { min = 160, children }: Props = $props()
</script>

<div class="field-grid" style="--field-min: {min}px">
    {@render children()}
</div>

<style lang="scss">
    .field-grid {
        display: grid;
        grid-template-columns: repeat(
            auto-fit,
            minmax(min(var(--field-min), 100%), 1fr)
        );
        gap: 14px;
        min-width: 0;

        > :global(*) {
            margin-bottom: 0 !important;
            min-width: 0;
        }

        @media (min-width: 640px) {
            > :global(.wide) {
                grid-column: span 2;
            }
        }
    }
</style>
