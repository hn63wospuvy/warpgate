<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        class?: string
        children: Snippet
    }

    const { class: className = '', children }: Props = $props()
</script>

<div class="chip-group {className}">{@render children()}</div>

<style>
    .chip-group {
        display: flex;
        gap: 8px;
        flex-wrap: wrap;
        min-width: 0;
    }
</style>
