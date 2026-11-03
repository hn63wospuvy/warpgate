<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        id?: string
        children: Snippet
    }

    const { id, children }: Props = $props()
</script>

<section class="panel" {id}>
    {@render children()}
</section>

<style lang="scss">
    .panel {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        overflow: hidden;
        scroll-margin-top: calc(var(--wg-topbar-height) + 16px);

        > :global(* + *) {
            border-top: 1px solid var(--wg-line);
        }
    }
</style>
