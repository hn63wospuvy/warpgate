<script lang="ts">
    import PageHeader from 'common/ui/PageHeader.svelte'
    import type { Snippet } from 'svelte'

    interface Props {
        title: string
        subtitle?: string
        class?: string
        extra?: Snippet
        /** Rendered above the title, e.g. a back link */
        back?: Snippet
    }

    const props: Props = $props()
</script>

<!-- Legacy wrapper kept for its props API; renders the redesign's PageHeader -->
<div class="page-summary-bar-wrap {props.class ?? ''}">
    <PageHeader
        title={props.title}
        subtitle={props.subtitle}
        actions={props.extra}
        back={props.back}
    />
</div>

<style>
    .page-summary-bar-wrap {
        min-width: 0;
    }
</style>
