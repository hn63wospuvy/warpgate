<script lang="ts">
    import { LockOpen, ShieldCheck } from '@lucide/svelte'
    import { Alert, Button } from '@sveltestrap/sveltestrap'
    import {
        api,
        type BlockedIpInfo,
        type LockedUserInfo,
        type SecurityStatus,
    } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import DelayedSpinner from 'common/DelayedSpinner.svelte'
    import { stringifyError } from 'common/errors'
    import RelativeDate from 'common/RelativeDate.svelte'
    import StatCard from 'common/StatCard.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { onMount } from 'svelte'

    let loading = $state(true)
    let error: string | undefined = $state()
    let status: SecurityStatus | undefined = $state()
    let blockedIps: BlockedIpInfo[] | undefined = $state()
    let lockedUsers: LockedUserInfo[] | undefined = $state()

    async function load() {
        loading = true
        error = undefined
        try {
            const [statusRes, ipsRes, usersRes] = await Promise.all([
                api.getSecurityStatus(),
                api.listBlockedIps(),
                api.listLockedUsers(),
            ])
            status = statusRes
            blockedIps = ipsRes
            lockedUsers = usersRes
        } catch (err) {
            error = await stringifyError(err)
        } finally {
            loading = false
        }
    }

    load()

    onMount(() => {
        const refreshTimer = setInterval(load, 30_000)
        return () => {
            clearInterval(refreshTimer)
        }
    })

    async function unblockIp(ip: string) {
        if (
            !confirm(
                `Unblock ${ip}? This allows new login attempts from this address.`,
            )
        ) {
            return
        }
        try {
            await api.unblockIp({ unblockIpRequest: { ip } })
            await load()
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    async function unlockUser(username: string) {
        if (
            !confirm(
                `Unlock ${username}? This allows the account to log in immediately.`,
            )
        ) {
            return
        }
        try {
            await api.unlockUser({ username })
            await load()
        } catch (err) {
            error = await stringifyError(err)
        }
    }
</script>

<div class="container-max-md">
    <PageHeader
        title="Login protection"
        subtitle="Addresses and accounts blocked after repeated failed sign-ins."
    />

    {#if error}
        <Alert
            color="danger"
            dismissible
            onclose={() => {
                error = undefined
            }}
        >
            {error}
            <Button color="link" size="sm" onclick={load}>Retry</Button>
        </Alert>
    {/if}

    {#if loading && !status}
        <DelayedSpinner />
    {:else}
        {#if status}
            <div class="stats-row">
                <StatCard
                    color={status.blockedIpCount > 0 ? 'danger' : undefined}
                    value={status.blockedIpCount}
                    label="Blocked IPs"
                />
                <StatCard
                    color={status.lockedUserCount > 0 ? 'warning' : undefined}
                    value={status.lockedUserCount}
                    label="Locked users"
                />
                <StatCard
                    value={status.failedAttemptsLastHour}
                    label="Failed attempts (1h)"
                />
                <StatCard
                    value={status.failedAttemptsLast24h}
                    label="Failed attempts (24h)"
                />
            </div>
        {/if}

        {#if blockedIps && blockedIps.length > 0}
            <div class="section-header">
                <h2>Blocked IPs</h2>
                <span class="badge text-bg-danger">{blockedIps.length}</span>
            </div>
            <div class="list wg-surface">
                {#each blockedIps as ip (ip.ipAddress)}
                    <div class="row-item">
                        <div class="main">
                            <span class="mono">{ip.ipAddress}</span>
                            <div class="meta">
                                Block #{ip.blockCount}
                                &middot; expires
                                <RelativeDate date={new Date(ip.expiresAt)} />
                            </div>
                        </div>
                        <AsyncButton
                            size="sm"
                            click={() => unblockIp(ip.ipAddress)}
                        >
                            <LockOpen size={14} />
                            Unblock
                        </AsyncButton>
                    </div>
                {/each}
            </div>
        {/if}

        {#if lockedUsers && lockedUsers.length > 0}
            <div class="section-header">
                <h2>Locked users</h2>
                <span class="badge text-bg-warning">{lockedUsers.length}</span>
            </div>
            <div class="list wg-surface">
                {#each lockedUsers as user (user.username)}
                    <div class="row-item">
                        <div class="main">
                            <strong>{user.username}</strong>
                            <div class="meta">
                                {#if user.expiresAt}
                                    expires
                                    <RelativeDate
                                        date={new Date(user.expiresAt)}
                                    />
                                {:else}
                                    manual unlock required
                                {/if}
                            </div>
                        </div>
                        <AsyncButton
                            size="sm"
                            click={() => unlockUser(user.username)}
                        >
                            <LockOpen size={14} />
                            Unlock
                        </AsyncButton>
                    </div>
                {/each}
            </div>
        {/if}

        {#if status && !blockedIps?.length && !lockedUsers?.length}
            <div class="all-clear wg-surface">
                <ShieldCheck size={18} />
                No addresses or accounts are blocked right now.
            </div>
        {/if}
    {/if}
</div>

<style lang="scss">
    .stats-row {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
        gap: 12px;
        margin-bottom: 1.75rem;
    }

    .section-header {
        display: flex;
        align-items: center;
        gap: 8px;
        margin: 0 0 10px;

        h2 {
            margin: 0;
            font: 600 16px var(--wg-sans);
        }
    }

    .list {
        overflow: hidden;
        margin-bottom: 1.75rem;
    }

    .row-item {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px 16px;
        padding: 14px 18px;
        border-bottom: 1px solid var(--wg-line);

        &:last-child {
            border-bottom: 0;
        }
    }

    .main {
        flex: 1 1 220px;
        min-width: 0;
    }

    .mono {
        font: 600 14px var(--wg-mono);
    }

    .meta {
        font-size: 13px;
        color: var(--wg-muted);
        margin-top: 3px;
    }

    .all-clear {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 16px 18px;
        color: var(--wg-muted);

        :global(svg) {
            color: var(--wg-ok);
        }
    }
</style>
