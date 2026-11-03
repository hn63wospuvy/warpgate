<script lang="ts">
    import { ArrowLeft, ChevronRight } from '@lucide/svelte'
    import StatusPill from 'admin/config/ui/StatusPill.svelte'
    import KindIcon from 'common/ui/KindIcon.svelte'
    import { kindLabel } from 'common/ui/kinds'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link } from 'svelte-spa-router'
    import { KIND_CHOICES } from './kindChoices'
</script>

<div class="choose-kind">
    <PageHeader
        title="Add a target"
        subtitle="Choose what kind of destination Warpgate will protect."
    >
        {#snippet back()}
            <a href="/config/targets" use:link>
                <ArrowLeft size={16} />
                Target configuration
            </a>
        {/snippet}
    </PageHeader>

    <div class="kind-grid">
        {#each KIND_CHOICES as kind (kind.value)}
            <a
                class="kind-card"
                href={`/config/targets/create/${kind.value}`}
                use:link
            >
                <KindIcon kind={kind.value} />
                <div class="text">
                    <div class="title">
                        {kindLabel(kind.value)}
                        {#if kind.experimental}
                            <StatusPill tone="warn">Experimental</StatusPill>
                        {/if}
                    </div>
                    <div class="description">{kind.description}</div>
                </div>
                <ChevronRight size={16} class="chevron" />
            </a>
        {/each}
    </div>
</div>

<style lang="scss">
    .choose-kind {
        max-width: 780px;
        min-width: 0;
    }

    .kind-grid {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(min(260px, 100%), 1fr));
        gap: 12px;
    }

    .kind-card {
        display: flex;
        align-items: center;
        gap: 14px;
        padding: 16px;
        min-width: 0;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        color: var(--wg-text);
        text-decoration: none !important;
        transition:
            background-color 0.15s,
            border-color 0.15s;

        &:hover {
            background: var(--wg-surface2);
            border-color: var(--wg-line-strong);
        }

        &:focus-visible {
            outline: none;
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }

        :global(.chevron) {
            flex: none;
            color: var(--wg-muted);
        }
    }

    .text {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 3px;
    }

    .title {
        display: flex;
        align-items: center;
        gap: 8px;
        font: 600 15px var(--wg-sans);
    }

    .description {
        font-size: 13px;
        line-height: 1.4;
        color: var(--wg-muted);
    }
</style>
