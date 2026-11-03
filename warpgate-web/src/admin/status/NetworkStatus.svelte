<script lang="ts">
    import { Radio, TriangleAlert } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import { api, ListenerState } from 'admin/lib/api'
    import HelpText from 'admin/lib/HelpText.svelte'
    import Loadable from 'common/Loadable.svelte'
    import RelativeDate from 'common/RelativeDate.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'

    const stateTones: Record<ListenerState, string> = {
        [ListenerState.Listening]: 'ok',
        [ListenerState.Disabled]: 'off',
        [ListenerState.BindFailed]: 'bad',
    }
</script>

<div class="container-max-md">
    <PageHeader
        title="Network status"
        subtitle="Protocol listeners, their certificates, and how client IPs are detected."
    />

    <h2 class="section-title">Protocol listeners</h2>
    <Loadable promise={api.getListenerStates()}>
        {#snippet children(listeners)}
            <div class="list wg-surface">
                {#each listeners as listener (listener.name)}
                    <div class="row-item listener">
                        <div class="tile {stateTones[listener.state]}">
                            <Radio size={16} />
                        </div>
                        <div class="main">
                            <div class="line">
                                <strong>{listener.name}</strong>
                                <span
                                    class="state {stateTones[listener.state]}"
                                >
                                    {listener.state}
                                </span>
                                <span class="address">{listener.address}</span>
                            </div>
                            {#if listener.error}
                                <Alert color="danger" class="mt-2 mb-0">
                                    {listener.error}
                                </Alert>
                            {/if}
                            {#each listener.certificates as cert, index}
                                <div class="meta">
                                    {listener.certificates.length > 1
                                        ? index === 0
                                            ? 'Default certificate'
                                            : 'SNI certificate'
                                        : 'Certificate'}:
                                    <span class="mono"
                                        >{cert.domains.join(', ')}</span
                                    >
                                    {#if cert.expiry}
                                        &middot;
                                        <span
                                            class:expired={cert.expiry <
                                                new Date()}
                                        >
                                            expires
                                            <RelativeDate date={cert.expiry} />
                                        </span>
                                    {/if}
                                </div>
                            {/each}
                        </div>
                    </div>
                {/each}
            </div>
        {/snippet}
    </Loadable>

    <h2 class="section-title">Client IP detection</h2>
    <p class="lead-text">
        Shows exactly how this client's IP is being detected by Warpgate.
    </p>
    <HelpText>
        Your setup must ensure that Warpgate can see the actual client's IP
        address instead of the IP of a reverse proxy or a load balancer. This
        ensures that both audit and login protection will work correctly.
    </HelpText>
    <Loadable promise={api.getIpEcho()}>
        {#snippet children(ipEcho)}
            <div class="list wg-surface">
                <div class="row-item kv">
                    <span class="key">Peer IP as seen by the server</span>
                    {#if !ipEcho.peerIp}
                        <span class="warn">
                            <TriangleAlert size={14} />
                            unknown
                        </span>
                    {:else}
                        <span class="mono">{ipEcho.peerIp}</span>
                    {/if}
                </div>
                <div class="row-item kv">
                    <span class="key">X-Forwarded-For header value</span>
                    {#if !ipEcho.xForwardedFor}
                        <span class="muted">not present</span>
                    {:else}
                        <span class="mono">{ipEcho.xForwardedFor}</span>
                    {/if}
                </div>
                <div class="row-item kv">
                    <span class="key">Trust X-Forwarded-* headers</span>
                    {#if !ipEcho.trustXForwardedHeaders && ipEcho.xForwardedFor}
                        <span class="warn">
                            <TriangleAlert size={14} />
                            disabled
                        </span>
                    {:else}
                        <span>
                            {ipEcho.trustXForwardedHeaders
                                ? 'enabled'
                                : 'disabled'}
                        </span>
                    {/if}
                </div>
                <div class="row-item kv">
                    <span class="key">Detected client IP</span>
                    {#if !ipEcho.clientIp}
                        <span class="warn">
                            <TriangleAlert size={14} />
                            unknown
                        </span>
                    {:else}
                        <span class="mono strong">{ipEcho.clientIp}</span>
                    {/if}
                </div>
            </div>
        {/snippet}
    </Loadable>
</div>

<style lang="scss">
    .section-title {
        font: 600 16px var(--wg-sans);
        margin: 0 0 10px;
    }

    .lead-text {
        color: var(--wg-muted);
        font-size: 14px;
        margin-bottom: 8px;
    }

    .list {
        overflow: hidden;
        margin-bottom: 1.75rem;
    }

    .row-item {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 16px;
        padding: 14px 18px;
        border-bottom: 1px solid var(--wg-line);

        &:last-child {
            border-bottom: 0;
        }

        &.listener {
            align-items: flex-start;
        }
    }

    .tile {
        width: 36px;
        height: 36px;
        border-radius: 10px;
        display: grid;
        place-items: center;
        flex: none;
        background: var(--wg-surface2);
        color: var(--wg-muted);

        &.ok {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        &.bad {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }

    .main {
        flex: 1 1 260px;
        min-width: 0;
    }

    .line {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 4px 10px;
        min-height: 36px;

        strong {
            font-weight: 600;
        }
    }

    .state {
        font: 600 11px var(--wg-mono);
        padding: 2px 7px;
        border-radius: 5px;
        background: var(--wg-surface2);
        color: var(--wg-muted);

        &.ok {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        &.bad {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }

    .address {
        margin-left: auto;
        font: 400 13px var(--wg-mono);
        color: var(--wg-muted);
    }

    .meta {
        font-size: 13px;
        color: var(--wg-muted);
        margin-top: 2px;
        overflow-wrap: anywhere;
    }

    .expired {
        color: var(--wg-danger);
    }

    .kv {
        justify-content: space-between;
        font-size: 14px;
    }

    .key {
        color: var(--wg-muted);
    }

    .mono {
        font-family: var(--wg-mono);
        font-size: 13px;
        overflow-wrap: anywhere;
    }

    .strong {
        font-weight: 600;
        color: var(--wg-text);
    }

    .muted {
        color: var(--wg-muted);
    }

    .warn {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        color: var(--wg-warn);
    }
</style>
