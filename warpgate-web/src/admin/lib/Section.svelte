<script lang="ts">
    import type { Snippet } from 'svelte'

    interface Props {
        id: string
        title: string
        bodyTitle?: string
        /** Muted line under the heading */
        description?: string
        class?: string
        hideHeading?: boolean
        /** Render without the surface card (for content that brings its own) */
        plain?: boolean
        /** Rendered at the right of the heading */
        actions?: Snippet
        children?: Snippet
    }

    const props: Props = $props()
</script>

<section
    data-section={props.id}
    data-section-title={props.title}
    class="sectioned-form-section {props.class ?? ''}"
    class:plain={props.plain}
    id={`${props.id}-heading`}
>
    {#if !props.hideHeading}
        <div class="section-heading">
            <div class="section-heading-text">
                <h2>{props.bodyTitle ?? props.title}</h2>
                {#if props.description}
                    <p>{props.description}</p>
                {/if}
            </div>
            {#if props.actions}
                <div class="section-actions">{@render props.actions()}</div>
            {/if}
        </div>
    {/if}
    {@render props.children?.()}
</section>

<style lang="scss">
    section {
        scroll-margin-top: calc(var(--wg-topbar-height, 60px) + 64px);
    }

    .sectioned-form-section {
        display: flex;
        flex-direction: column;
        gap: 16px;
        margin: 0 0 16px;
        padding: 20px;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        min-width: 0;

        &.plain {
            padding: 0;
            background: none;
            border: 0;
        }

        // Bootstrap form groups bring their own bottom margins; the section's
        // gap already spaces its children.
        > :global(:last-child) {
            margin-bottom: 0 !important;
        }
    }

    .section-heading {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-start;
        gap: 8px 12px;
    }

    .section-heading-text {
        flex: 1 1 220px;
        display: flex;
        flex-direction: column;
        gap: 4px;
        min-width: 0;
    }

    h2 {
        margin: 0;
        font: 600 15px var(--wg-sans);
        letter-spacing: 0;
    }

    p {
        margin: 0;
        font-size: 14px;
        color: var(--wg-muted);
    }

    .section-actions {
        display: flex;
        gap: 8px;
        flex-wrap: wrap;
    }
</style>
