<script lang="ts">
    import { Inbox, Plus, Ticket as TicketIcon } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import {
        api,
        type Ticket,
        type TicketRequest,
        TicketRequestStatus,
    } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { formatDurationAsHumantime } from 'common/duration'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import Loadable from 'common/Loadable.svelte'
    import RelativeDate from 'common/RelativeDate.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { showToast } from 'common/ui/toast'
    import { link } from 'svelte-spa-router'
    import CreateTicketModal from './CreateTicketModal.svelte'
    import ListSurface from './ui/ListSurface.svelte'
    import Segmented from './ui/Segmented.svelte'
    import StatusPill from './ui/StatusPill.svelte'
    import Tag from './ui/Tag.svelte'

    interface Props {
        /** Open the "New ticket" modal right away (the /tickets/create route) */
        openCreate?: boolean
    }

    const { openCreate = false }: Props = $props()

    let error: string | undefined = $state()
    let tickets: Ticket[] | undefined = $state()
    let requests: TicketRequest[] | undefined = $state()
    let requestHistoryFilter: TicketRequestStatus | '' = $state('')
    // svelte-ignore state_referenced_locally -- only the initial value matters
    let createOpen = $state(openCreate && $adminPermissions.ticketsCreate)

    let pendingRequestCount = $derived(
        requests?.filter(r => r.status === TicketRequestStatus.Pending)
            .length ?? 0,
    )
    let filteredHistory = $derived.by(() => {
        if (!requests) {
            return []
        }
        const nonPending = requests.filter(
            r => r.status !== TicketRequestStatus.Pending,
        )
        if (!requestHistoryFilter) {
            return nonPending
        }
        return nonPending.filter(r => r.status === requestHistoryFilter)
    })

    async function loadTickets() {
        tickets = await api.getTickets()
    }

    async function loadRequests() {
        if (!$adminPermissions.ticketRequestsManage) {
            return
        }
        requests = await api.getTicketRequests({})
    }

    async function load() {
        await Promise.all([loadTickets(), loadRequests()])
    }

    const initPromise = load()

    async function deleteTicket(ticket: Ticket) {
        try {
            await api.deleteTicket({ id: ticket.id })
            await loadTickets()
            showToast('Ticket revoked')
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    type TicketState = 'active' | 'expired' | 'used'

    function ticketState(ticket: Ticket): TicketState {
        if (ticket.expiry && ticket.expiry <= new Date()) {
            return 'expired'
        }
        if (ticket.usesLeft === 0) {
            return 'used'
        }
        return 'active'
    }

    function formatExpiry(date: Date): string {
        return date.toLocaleString(undefined, {
            dateStyle: 'medium',
            timeStyle: 'short',
        })
    }

    function requestTone(
        status: TicketRequestStatus,
    ): 'ok' | 'danger' | 'warn' | 'muted' {
        switch (status) {
            case TicketRequestStatus.Approved:
                return 'ok'
            case TicketRequestStatus.Denied:
                return 'danger'
            case TicketRequestStatus.Pending:
                return 'warn'
            default:
                return 'muted'
        }
    }
</script>

<div class="tickets-page">
    <PageHeader
        title="Tickets"
        subtitle="Temporary access to one target, without creating a full account."
    >
        {#snippet actions()}
            <button
                type="button"
                class="btn btn-primary"
                disabled={!$adminPermissions.ticketsCreate}
                onclick={() => (createOpen = true)}
            >
                <Plus size={16} />
                New ticket
            </button>
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <Loadable promise={initPromise}>
        {#if $adminPermissions.ticketRequestsManage && pendingRequestCount}
            <a class="pending-banner" href="/status/requests" use:link>
                <Inbox size={16} />
                <span>
                    {pendingRequestCount}
                    pending request{pendingRequestCount === 1 ? '' : 's'}
                    awaiting action
                </span>
                <span class="go">Review &rarr;</span>
            </a>
        {/if}

        {#if tickets}
            <div class="section-head">
                <h2>Active tickets</h2>
                {#if tickets.length}
                    <span class="count">{tickets.length}</span>
                {/if}
            </div>
            {#if tickets.length}
                <ListSurface>
                    <div class="list-group">
                        {#each tickets as ticket (ticket.id)}
                            {@const st = ticketState(ticket)}
                            <div class="list-group-item">
                                <div class="row-lead">
                                    <div class="row-tile">
                                        <TicketIcon size={17} />
                                    </div>
                                    <div class="row-text">
                                        <div class="row-title mono">
                                            {ticket.target}
                                        </div>
                                        <div class="row-desc">
                                            for
                                            <span class="mono"
                                                >{ticket.username}</span
                                            >
                                            {#if ticket.description}
                                                · {ticket.description}
                                            {/if}
                                        </div>
                                    </div>
                                </div>
                                <div class="row-meta wide">
                                    {#if ticket.expiry}
                                        {st === 'expired'
                                            ? 'Expired'
                                            : 'Expires'}
                                        {formatExpiry(ticket.expiry)}
                                    {:else}
                                        No expiry
                                    {/if}
                                    ·
                                    {#if ticket.usesLeft != null}
                                        {ticket.usesLeft}
                                        {ticket.usesLeft === 1 ? 'use' : 'uses'}
                                        left
                                    {:else}
                                        unlimited uses
                                    {/if}
                                    <div class="created">
                                        Created
                                        <RelativeDate date={ticket.created} />
                                    </div>
                                </div>
                                {#if ticket.selfService}
                                    <Tag outlined={false}>self-service</Tag>
                                {/if}
                                {#if st === 'active'}
                                    <StatusPill tone="ok">Active</StatusPill>
                                {:else if st === 'expired'}
                                    <StatusPill>Expired</StatusPill>
                                {:else}
                                    <StatusPill tone="danger"
                                        >Used up</StatusPill
                                    >
                                {/if}
                                <AsyncButton
                                    size="sm"
                                    color="secondary"
                                    type="button"
                                    click={() => deleteTicket(ticket)}
                                    disabled={!$adminPermissions.ticketsDelete}
                                >
                                    Revoke
                                </AsyncButton>
                            </div>
                        {/each}
                    </div>
                </ListSurface>
            {:else}
                <EmptyState
                    title="No active tickets"
                    hint="Tickets are secret keys that allow access to one specific target without any additional authentication"
                />
            {/if}
        {/if}

        {#if $adminPermissions.ticketRequestsManage && requests}
            <div class="section-head">
                <h2>Request history</h2>
                <Segmented
                    size="sm"
                    bind:value={requestHistoryFilter}
                    ariaLabel="Filter request history"
                    options={[
                        { value: '', label: 'All' },
                        {
                            value: TicketRequestStatus.Approved,
                            label: 'Approved',
                        },
                        {
                            value: TicketRequestStatus.Denied,
                            label: 'Denied',
                        },
                    ]}
                />
            </div>
            {#if filteredHistory.length}
                <ListSurface>
                    <div class="list-group">
                        {#each filteredHistory as request (request.id)}
                            <div class="list-group-item">
                                <div class="row-lead">
                                    <div class="row-text">
                                        <div class="row-title">
                                            <span class="mono"
                                                >{request.username ??
                                                    request.userId}</span
                                            >
                                            &rarr;
                                            <span class="mono"
                                                >{request.targetName ??
                                                    request.targetId}</span
                                            >
                                        </div>
                                        {#if request.description}
                                            <div class="row-desc">
                                                {request.description}
                                            </div>
                                        {/if}
                                        {#if request.requestedDurationSeconds}
                                            <div class="row-desc">
                                                Duration:
                                                {formatDurationAsHumantime(
                                                    request.requestedDurationSeconds,
                                                )}
                                            </div>
                                        {/if}
                                        {#if request.resolvedByUserId}
                                            <div class="row-desc">
                                                {request.status ===
                                                TicketRequestStatus.Approved
                                                    ? 'Approved'
                                                    : 'Denied'}
                                                by
                                                {request.resolvedByUsername ??
                                                    request.resolvedByUserId}
                                            </div>
                                        {/if}
                                        {#if request.status ===
                                            TicketRequestStatus.Approved &&
                                            !request.ticketId}
                                            <div class="row-desc accent">
                                                Awaiting user activation
                                            </div>
                                        {/if}
                                        {#if request.denyReason}
                                            <div class="row-desc danger">
                                                Reason: {request.denyReason}
                                            </div>
                                        {/if}
                                    </div>
                                </div>
                                <div class="row-end">
                                    <span class="when">
                                        <RelativeDate date={request.created} />
                                    </span>
                                    <StatusPill
                                        tone={requestTone(request.status)}
                                    >
                                        {request.status}
                                    </StatusPill>
                                </div>
                            </div>
                        {/each}
                    </div>
                </ListSurface>
            {:else if requestHistoryFilter}
                <EmptyState title="No matching requests" />
            {:else}
                <EmptyState
                    title="No request history"
                    hint="Resolved ticket requests will appear here"
                />
            {/if}
        {/if}
    </Loadable>
</div>

{#if createOpen}
    <CreateTicketModal bind:isOpen={createOpen} created={loadTickets} />
{/if}

<style lang="scss">
    .tickets-page {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }

    .section-head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px;
        margin: 8px 0 12px;

        h2 {
            margin: 0;
            font: 600 15px var(--wg-sans);
            letter-spacing: 0;
        }

        :global(.segmented) {
            margin-left: auto;
        }
    }

    .count {
        font: 500 12px var(--wg-mono);
        padding: 1px 8px;
        border-radius: 99px;
        background: var(--wg-surface2);
        color: var(--wg-muted);
    }

    .pending-banner {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 12px 16px;
        margin-bottom: 16px;
        border-radius: var(--wg-radius-lg);
        background: var(--wg-warn-soft);
        color: var(--wg-text);
        font-size: 14px;
        text-decoration: none !important;

        :global(svg) {
            color: var(--wg-warn);
            flex: none;
        }

        .go {
            margin-left: auto;
            font-weight: 600;
            white-space: nowrap;
        }
    }

    .mono {
        font-family: var(--wg-mono);
    }

    .row-meta.wide {
        flex: 1 1 200px;
    }

    .created {
        font-size: 12px;
        opacity: 0.8;
    }

    .when {
        font-size: 12px;
        white-space: nowrap;
    }

    .accent {
        color: var(--wg-accent-strong);
    }

    .danger {
        color: var(--wg-danger);
    }
</style>
