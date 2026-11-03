<script lang="ts">
    import type { Snippet } from 'svelte'
    import Router, {
        type RouteDetail,
        type WrappedComponent,
    } from 'svelte-spa-router'

    interface Props {
        routes: Record<string, WrappedComponent>
        prefix: string
        /** Kept for API compatibility; the app shell's sidebar now handles navigation */
        returnLink?: boolean
        navItems: Snippet<[sidebarMode: boolean]>
    }

    const { routes, prefix, navItems }: Props = $props()

    let hasSubroute = $state(false)

    function onRouteLoading(detail: RouteDetail) {
        hasSubroute = detail.route !== ''
    }
</script>

<div class:d-none={!hasSubroute}>
    <Router {routes} {prefix} {onRouteLoading} />
</div>

{#if !hasSubroute}
    <div class="nav-grid">
        {@render navItems(false)}
    </div>
{/if}

<style lang="scss">
    .nav-grid {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
        gap: 12px;
    }
</style>
