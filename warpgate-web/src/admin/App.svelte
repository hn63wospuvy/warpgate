<script lang="ts">
    import { Alert } from '@sveltestrap/sveltestrap'
    import Loadable from 'common/Loadable.svelte'
    import Redirect from 'common/Redirect.svelte'
    import AppShell from 'common/shell/AppShell.svelte'
    import { reloadServerInfo, serverInfo } from 'gateway/lib/store'
    import { get } from 'svelte/store'
    import Router, {
        push,
        type RouteDetail,
        router,
        type WrappedComponent,
    } from 'svelte-spa-router'
    import { wrap } from 'svelte-spa-router/wrap'
    import AnalyticsConsentModal from './AnalyticsConsentModal.svelte'
    import { ADMIN_PERMISSIONS } from './lib/store'

    let showAnalyticsModal = $state(false)
    $effect(() => {
        if (
            ($serverInfo?.shouldPromptAnalytics ?? false) &&
            $serverInfo?.adminPermissions?.configEdit
        ) {
            setTimeout(() => {
                showAnalyticsModal = true
            }, 1000)
        }
    })

    async function init() {
        await reloadServerInfo()
        const adminPermissions = get(serverInfo)?.adminPermissions
        if (
            !get(serverInfo)?.username ||
            !adminPermissions ||
            !ADMIN_PERMISSIONS.some(p => adminPermissions[p.key])
        ) {
            // Not logged in: redirect to the (gateway) login page, preserving this admin
            // URL — hash route included — as `next` so we return exactly here afterwards.
            // (The admin shell is no longer server-gated, so this runs client-side where
            // the SPA hash route is known.)
            const next = location.pathname + location.hash
            location.assign(
                `/@warpgate#/login?next=${encodeURIComponent(next)}`,
            )
            await new Promise(() => undefined)
        }
        if (get(serverInfo)?.needsMfaSetup) {
            location.assign('/@warpgate#/mfa-setup')
            await new Promise(() => undefined)
        }
    }

    const initPromise = init()

    const routes: Record<string, WrappedComponent> = {
        '/': wrap({
            component: Redirect,
            props: { to: '/status/sessions' },
        }),
        '/status/recordings/:id': wrap({
            asyncComponent: () => import('./status/Recording.svelte'),
        }),
        '/recordings': wrap({
            asyncComponent: () => import('./status/Recordings.svelte'),
        }),
        '/status': wrap({
            asyncComponent: () => import('./status/Status.svelte'),
        }),
        '/log': wrap({
            asyncComponent: () => import('./Log.svelte'),
        }),
        '/log/user/:id': wrap({
            asyncComponent: () => import('./Log.svelte'),
            props: {
                filterKind: 'user',
            },
        }),
        '/log/access-role/:id': wrap({
            asyncComponent: () => import('./Log.svelte'),
            props: {
                filterKind: 'access-role',
            },
        }),
        '/log/admin-role/:id': wrap({
            asyncComponent: () => import('./Log.svelte'),
            props: {
                filterKind: 'admin-role',
            },
        }),
        '/config': wrap({
            asyncComponent: () => import('./config/Config.svelte'),
        }),
    }
    // biome-ignore lint/style/noNonNullAssertion: x
    routes['/config/*'] = routes['/config']!
    // biome-ignore lint/style/noNonNullAssertion: x
    routes['/status/*'] = routes['/status']!

    const wideMode = $derived(router.location.startsWith('/log'))
</script>

<Loadable promise={initPromise}>
    <AppShell app="admin" route={router.location} wide={wideMode}>
        {#if $serverInfo?.configWarnings?.length}
            <Alert color="warning" fade={false} class="mb-3">
                <strong>Issues found:</strong>
                <ul class="mb-0 mt-2">
                    {#each $serverInfo.configWarnings as warning (warning)}
                        <li>{warning}</li>
                    {/each}
                </ul>
            </Alert>
        {/if}
        <Router {routes} />
    </AppShell>
</Loadable>

{#if showAnalyticsModal}
    <AnalyticsConsentModal bind:isOpen={showAnalyticsModal} />
{/if}
