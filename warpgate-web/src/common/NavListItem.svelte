<script lang="ts">
    import { ChevronRight } from '@lucide/svelte'
    import type { LucideIcon } from 'common/ui/kinds'
    import type { Snippet } from 'svelte'
    import { link, router } from 'svelte-spa-router'
    import { classnames } from './helpers'

    interface Props {
        class?: string
        title?: string
        titleSnippet?: Snippet<[]>
        description?: string
        descriptionSnippet?: Snippet<[]>
        addonSnippet?: Snippet<[]>
        /** Optional leading icon tile */
        icon?: LucideIcon
        href: string
        small?: boolean
    }

    let {
        title,
        titleSnippet,
        class: className,
        description,
        descriptionSnippet,
        addonSnippet,
        icon: Icon,
        href,
        small,
    }: Props = $props()

    let active = $derived(router.loc.location === href)
    let classes = $derived(
        classnames(
            className,
            'nav-card',
            small ? 'sm' : false,
            active ? 'active' : false,
        ),
    )
</script>

<a class={classes} {href} use:link>
    {#if Icon}
        <div class="tile" aria-hidden="true"><Icon size={18} /></div>
    {/if}
    <div class="text">
        <div class="title">
            {#if titleSnippet}
                {@render titleSnippet()}
            {:else}
                {title}
            {/if}
        </div>
        {#if descriptionSnippet || description}
            <div class="description">
                {#if descriptionSnippet}
                    {@render descriptionSnippet()}
                {:else}
                    {description}
                {/if}
            </div>
        {/if}
    </div>
    {@render addonSnippet?.()}
    <div class="chevron" aria-hidden="true">
        <ChevronRight size={16} />
    </div>
</a>

<style lang="scss">
    .nav-card {
        display: flex;
        align-items: center;
        gap: 14px;
        width: 100%;
        min-width: 0;
        padding: 16px 18px;
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        color: var(--wg-text);
        text-decoration: none !important;
        cursor: pointer;
        transition:
            background-color 0.15s,
            border-color 0.15s;

        &:hover {
            background: var(--wg-surface2);
            border-color: var(--wg-line-strong);
        }

        &.active {
            border-color: var(--wg-accent);
            background: var(--wg-accent-soft);

            .title {
                color: var(--wg-accent-strong);
            }
        }

        &:focus-visible {
            outline: none;
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }
    }

    .tile {
        width: 38px;
        height: 38px;
        border-radius: 10px;
        display: grid;
        place-items: center;
        flex: none;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
    }

    .text {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 3px;
    }

    .title {
        font: 600 15px var(--wg-sans);
        color: var(--wg-text);
        overflow-wrap: anywhere;
    }

    .description {
        font-size: 13px;
        line-height: 1.4;
        color: var(--wg-muted);
    }

    .chevron {
        flex: none;
        color: var(--wg-muted);
        display: grid;
        place-items: center;
    }

    .sm {
        padding: 10px 12px;
        gap: 10px;

        .title {
            font-size: 14px;
        }

        .description {
            font-size: 12px;
        }

        .chevron {
            display: none;
        }
    }
</style>
