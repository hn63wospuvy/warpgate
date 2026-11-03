<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        class?: string
        children?: Snippet
    }

    const props: Props = $props()
</script>

<small class="help-text {props.class ?? ''}">
    {@render props.children?.()}
</small>

<style>
    small {
        display: block;
        color: var(--wg-muted);
        font-size: 13px;
        line-height: 1.45;
        margin: 6px 0 16px;
        text-wrap: pretty;
    }
</style>
