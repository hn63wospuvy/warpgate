<script lang="ts">
    import { ArrowRight } from '@lucide/svelte'
    import { Button } from '@sveltestrap/sveltestrap'
    import BannerModal from 'common/BannerModal.svelte'
    import DelayedSpinner from 'common/DelayedSpinner.svelte'
    import Loadable from 'common/Loadable.svelte'
    import AppShell from 'common/shell/AppShell.svelte'
    import { reloadServerInfo, serverInfo } from 'gateway/lib/store'
    import { get } from 'svelte/store'
    import Router, { push, type RouteDetail, router } from 'svelte-spa-router'
    import { wrap } from 'svelte-spa-router/wrap'
    import { type AuthStateResponseInternal, api } from './lib/api'

    let redirecting = $state(false)
    let serverInfoPromise = reloadServerInfo()
    let webAuthRequests: AuthStateResponseInternal[] = $state([])
    let doNotShowAuthRequests = $state(false)

    async function init() {
        await serverInfoPromise
    }

    function onPageResume() {
        redirecting = false
    }

    async function reloadWebAuthRequests() {
        webAuthRequests = await api.getWebAuthRequests()
    }

    async function requireLogin(detail: RouteDetail) {
        await serverInfoPromise
        if (!get(serverInfo)?.username) {
            let url = `${location.pathname}#${detail.location}`
            if (detail.querystring) {
                url += `?${detail.querystring}`
            }
            push(`/login?next=${encodeURIComponent(url)}`)
            return false
        }
        if (
            get(serverInfo)?.needsMfaSetup &&
            detail.location !== '/mfa-setup'
        ) {
            push('/mfa-setup')
            return false
        }
        return true
    }

    async function requireMfaSetupPending(detail: RouteDetail) {
        if (!(await requireLogin(detail))) {
            return false
        }
        if (!get(serverInfo)?.needsMfaSetup) {
            push('/')
            return false
        }
        return true
    }

    const routes = {
        '/': wrap({
            asyncComponent: () => import('./TargetList.svelte'),
            props: {
                'on:navigation': () => (redirecting = true),
            },
            conditions: [requireLogin],
        }),
        '/profile': wrap({
            asyncComponent: () => import('./Profile.svelte'),
            conditions: [requireLogin],
        }),
        '/profile/api-tokens': wrap({
            asyncComponent: () => import('./ProfileApiTokens.svelte'),
            conditions: [requireLogin],
        }),
        '/profile/credentials': wrap({
            asyncComponent: () => import('./ProfileCredentials.svelte'),
            conditions: [requireLogin],
        }),
        '/ticket-requests': wrap({
            asyncComponent: () => import('./TicketRequests.svelte'),
            conditions: [requireLogin],
        }),
        '/mfa-setup': wrap({
            asyncComponent: () => import('./MfaSetup.svelte'),
            conditions: [requireMfaSetupPending],
        }),
        '/login': wrap({
            asyncComponent: () => import('./Login.svelte'),
        }),
        '/login/:stateId': wrap({
            asyncComponent: () => import('./OutOfBandAuth.svelte'),
            conditions: [requireLogin],
            userData: {
                doNotShowAuthRequests: true,
            },
        }),
    }

    const initPromise = init()
    let socket: WebSocket | null = null

    $effect(() => {
        $serverInfo?.username // trigger effect on username change
        try {
            socket?.close()
        } catch {
            // ignore
        }
        socket = null
        if ($serverInfo?.username) {
            socket = new WebSocket(
                `wss://${location.host}/@warpgate/api/auth/web-auth-requests/stream`,
            )
            socket.addEventListener('message', () => {
                reloadWebAuthRequests()
            })
            reloadWebAuthRequests()
        }
    })

    // Sign-in flows render full-screen; everything else lives in the app shell
    const useShell = $derived(
        !!$serverInfo?.username &&
            !$serverInfo.needsMfaSetup &&
            !router.location.startsWith('/login') &&
            router.location !== '/mfa-setup',
    )

    function onRouteLoaded(detail: RouteDetail) {
        doNotShowAuthRequests = !!(
            detail.userData as { doNotShowAuthRequests?: boolean }
        )?.doNotShowAuthRequests
    }
</script>

<svelte:window on:pageshow={onPageResume} />

<BannerModal banner={$serverInfo?.banner ?? ''} />

<Loadable promise={initPromise}>
    {#if redirecting}
        <DelayedSpinner />
    {:else if useShell}
        <AppShell app="gateway" route={router.location}>
            {#if !doNotShowAuthRequests && !$serverInfo?.needsMfaSetup}
                {#each webAuthRequests as authRequest (authRequest.id)}
                    <Button
                        color="success"
                        class="mb-4 d-flex align-items-center w-100 text-start"
                        on:click={() => {
                            push(`/login/${authRequest.id}`)
                        }}
                    >
                        <div>
                            <strong class="d-block">
                                {authRequest.protocol}
                                authentication request
                            </strong>
                            {#if authRequest.address}
                                <small> From {authRequest.address} </small>
                            {/if}
                        </div>
                        <ArrowRight class="ms-auto" size={18} />
                    </Button>
                {/each}
            {/if}
            <Router {routes} {onRouteLoaded} />
        </AppShell>
    {:else}
        <div class="standalone">
            <Router {routes} {onRouteLoaded} />
        </div>
    {/if}
</Loadable>

<style lang="scss">
    .standalone {
        min-height: 100vh;
        display: flex;
        flex-direction: column;
    }
</style>
