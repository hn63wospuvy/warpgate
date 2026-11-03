<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        title: string
        class?: string
        children?: Snippet
    }

    const props: Props = $props()
</script>

<div class="subsection {props.class ?? ''}">
    <div class="heading">{props.title}</div>
    <div class="body">
        {@render props.children?.()}
    </div>
</div>

<style>
    .subsection {
        display: flex;
        flex-direction: column;
        gap: 10px;
        padding-top: 16px;
        border-top: 1px solid var(--wg-line);
        min-width: 0;
    }

    .heading {
        font: 600 11px var(--wg-sans);
        text-transform: uppercase;
        letter-spacing: 0.06em;
        color: var(--wg-muted);
    }

    .body {
        min-width: 0;
    }
</style>
