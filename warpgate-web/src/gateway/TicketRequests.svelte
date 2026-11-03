<script lang="ts">
    import {
        Check,
        Clock,
        EyeOff,
        Plus,
        Ticket,
        TriangleAlert,
        X,
    } from '@lucide/svelte'
    import {
        Alert,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import AsyncButton from 'common/AsyncButton.svelte'
    import ConnectionInstructions from 'common/ConnectionInstructions.svelte'
    import {
        formatDurationAsHumantime,
        parseHumantimeDuration,
    } from 'common/duration'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import { routeQueryParams } from 'common/helpers'
    import Loadable from 'common/Loadable.svelte'
    import RelativeDate from 'common/RelativeDate.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import {
        type ActivatedTicketTargetInfo,
        api,
        type MyTicketModel,
        type TicketRequestModel,
        TicketRequestStatus,
        type TicketRequestTarget,
    } from 'gateway/lib/api'
    import { serverInfo } from 'gateway/lib/store'
    import { onMount } from 'svelte'
    import Panel from './profile/Panel.svelte'

    // Matches the server-side limit in warpgate-core/src/ticket_requests.rs
    const DESCRIPTION_MAX_LENGTH = 2000

    // Prefill from #/ticket-requests?target=x&description=y&duration=8h
    // `target` is what makes such a link meaningful; the other params are only
    // honoured alongside it, so a link can't open a plausible-looking prefilled
    // request against whichever target happens to be first in the dropdown.
    const urlParams = routeQueryParams()
    const paramTarget = urlParams.get('target')
    const paramDescription = paramTarget ? urlParams.get('description') : null
    const paramDuration = paramTarget ? urlParams.get('duration') : null

    let error: string | undefined = $state()
    let success: string | undefined = $state()
    let lastSecret: string | undefined = $state()
    let lastTarget: ActivatedTicketTargetInfo | undefined = $state()
    let requests: TicketRequestModel[] | undefined = $state()
    let tickets: MyTicketModel[] | undefined = $state()
    let ticketRequestTargets: TicketRequestTarget[] | undefined = $state()
    let showForm = $state(!!paramTarget)
    let showAllRequests = $state(false)
    let now = $state(Date.now())

    onMount(() => {
        const interval = setInterval(() => {
            now = Date.now()
        }, 1000)
        return () => clearInterval(interval)
    })

    const REQUEST_PAGE_SIZE = 25
    let visibleRequests = $derived.by(() => {
        if (!requests) {
            return []
        }
        if (showAllRequests) {
            return requests
        }
        return requests.slice(0, REQUEST_PAGE_SIZE)
    })

    let selectedTarget = $state(paramTarget ?? '')
    let description = $state(
        [...(paramDescription ?? '')].slice(0, DESCRIPTION_MAX_LENGTH).join(''),
    )
    let descriptionTouched = $state(false)
    let durationText = $state(paramDuration || '8h')

    let maxDurationSeconds = $derived($serverInfo?.ticketMaxDurationSeconds)

    let unavailableTarget = $derived.by(() => {
        if (!selectedTarget || !ticketRequestTargets) {
            return undefined
        }
        return ticketRequestTargets.some(t => t.name === selectedTarget)
            ? undefined
            : selectedTarget
    })

    let durationSeconds = $derived(parseHumantimeDuration(durationText))

    let durationError = $derived.by(() => {
        if (durationText.trim() && !durationSeconds) {
            return 'Invalid duration. Examples: 30m, 8h, 1d, 2h30m'
        }
        if (!durationSeconds || !maxDurationSeconds) {
            return undefined
        }
        if (durationSeconds > maxDurationSeconds) {
            return `Maximum duration: ${formatDurationAsHumantime(maxDurationSeconds)}`
        }
        return undefined
    })

    let descriptionRequired = $derived(
        $serverInfo?.ticketRequireDescription ?? false,
    )
    let descriptionMissing = $derived(
        descriptionRequired && !description.trim(),
    )

    let formInvalid = $derived(
        !!durationError || descriptionMissing || !!unavailableTarget,
    )

    async function load() {
        const [r, t, trt] = await Promise.all([
            api.getMyTicketRequests(),
            api.getMyTickets(),
            api.getTicketRequestTargets(),
        ])
        requests = r
        tickets = t
        ticketRequestTargets = trt
        // Never override an explicit selection
        if (ticketRequestTargets[0] && !selectedTarget) {
            selectedTarget = ticketRequestTargets[0].name
        }
    }

    const initPromise = load()

    async function createRequest() {
        if (formInvalid) {
            return
        }
        error = undefined
        success = undefined
        lastSecret = undefined
        lastTarget = undefined
        try {
            const result = await api.createTicketRequest({
                createTicketRequestBody: {
                    targetName: selectedTarget,
                    durationSeconds: durationSeconds || undefined,
                    description: description || undefined,
                },
            })
            if (result.autoApprovedTicketSecret) {
                success = 'Ticket was auto-approved'
                lastSecret = result.autoApprovedTicketSecret
                lastTarget = result.target
            } else {
                success = 'Request submitted and is pending admin approval'
            }
            showForm = false
            description = ''
            descriptionTouched = false
            await load()
        } catch (err) {
            error = await stringifyError(err)
            throw err
        }
    }

    function openRequestForm() {
        showForm = true
        error = undefined
        success = undefined
        lastSecret = undefined
        lastTarget = undefined
        descriptionTouched = false
    }

    async function activateRequest(request: TicketRequestModel) {
        error = undefined
        success = undefined
        lastSecret = undefined
        lastTarget = undefined
        try {
            const result = await api.activateTicketRequest({ id: request.id })
            if (result.secret) {
                success = 'Ticket activated'
                lastSecret = result.secret
                lastTarget = result.target
            }
            showForm = false
            await load()
        } catch (err) {
            error = await stringifyError(err)
            throw err
        }
    }

    async function deleteTicket(ticket: MyTicketModel) {
        try {
            await api.deleteMyTicket({ id: ticket.id })
            await load()
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    const STATUS_STYLE: Record<
        TicketRequestStatus,
        { icon: typeof Clock; tone: string }
    > = {
        [TicketRequestStatus.Pending]: { icon: Clock, tone: 'warn' },
        [TicketRequestStatus.Approved]: { icon: Check, tone: 'ok' },
        [TicketRequestStatus.Denied]: { icon: X, tone: 'danger' },
    }

    function statusStyle(status: TicketRequestStatus) {
        return STATUS_STYLE[status] ?? STATUS_STYLE[TicketRequestStatus.Pending]
    }
</script>

<PageHeader
    title="Access requests"
    subtitle="Ask for temporary access to a target. Approved requests become personal tickets."
>
    {#snippet actions()}
        <button type="button" class="btn btn-primary" onclick={openRequestForm}>
            <Plus size={16} />
            Request a ticket
        </button>
    {/snippet}
</PageHeader>

<div class="page">
    {#if error}
        <Alert color="danger" fade={false}>{error}</Alert>
    {/if}

    {#if success}
        <Alert color="success" fade={false}>
            {success}
        </Alert>
        {#if lastSecret && lastTarget}
            <Panel>
                <div class="secret">
                    <div class="notice warn">
                        <TriangleAlert size={16} />
                        <span>
                            <strong>Personal use only</strong>
                            &mdash; do not share this secret. It grants access
                            as your account.
                        </span>
                    </div>
                    <div class="notice">
                        <EyeOff size={16} />
                        <span>
                            The secret is only shown once &mdash; you won't be
                            able to see it again.
                        </span>
                    </div>
                    <ConnectionInstructions
                        targetName={lastTarget.name}
                        targetKind={lastTarget.kind}
                        username={$serverInfo?.username}
                        ticketSecret={lastSecret}
                        targetExternalHost={lastTarget.externalHost}
                        targetDefaultDatabaseName={lastTarget.defaultDatabaseName}
                    />
                </div>
            </Panel>
        {/if}
    {/if}

    <Loadable promise={initPromise}>
        <Modal isOpen={showForm} toggle={() => (showForm = false)}>
            <ModalHeader toggle={() => (showForm = false)}>
                Request a ticket
            </ModalHeader>
            <ModalBody>
                {#if ticketRequestTargets?.length}
                    {#if unavailableTarget}
                        <Alert color="warning" fade={false}>
                            <strong>{unavailableTarget}</strong>
                            is not available for ticket requests. Select a
                            target below.
                        </Alert>
                    {/if}

                    <form
                        class="request-form"
                        onsubmit={e => e.preventDefault()}
                    >
                        <label class="field">
                            Target
                            <select
                                bind:value={selectedTarget}
                                class="form-select mono"
                                required
                            >
                                {#each ticketRequestTargets as target (target.name)}
                                    <option value={target.name}>
                                        {target.name}
                                    </option>
                                {/each}
                            </select>
                        </label>

                        <label class="field">
                            {descriptionRequired
                                ? 'Reason (required)'
                                : 'Reason'}
                            <input
                                type="text"
                                bind:value={description}
                                class="form-control"
                                class:is-invalid={descriptionMissing &&
                                    descriptionTouched}
                                placeholder="Why do you need access?"
                                maxlength="2000"
                                onblur={() => (descriptionTouched = true)}
                            >
                            {#if descriptionMissing}
                                <small class="form-text">
                                    A description is required for ticket
                                    requests.
                                </small>
                            {/if}
                        </label>

                        <label class="field">
                            Duration
                            <input
                                type="text"
                                bind:value={durationText}
                                class="form-control mono"
                                class:is-invalid={!!durationError}
                                placeholder="e.g. 8h, 30m, 1d"
                            >
                            {#if durationError}
                                <small class="form-text invalid">
                                    {durationError}
                                </small>
                            {:else if maxDurationSeconds}
                                <small class="form-text">
                                    Maximum:
                                    {formatDurationAsHumantime(
                                        maxDurationSeconds,
                                    )}
                                </small>
                            {:else}
                                <small class="form-text">
                                    Examples: 30m, 8h, 1d, 2h30m
                                </small>
                            {/if}
                        </label>
                    </form>
                {:else if ticketRequestTargets}
                    <EmptyState
                        title="No targets available"
                        hint={unavailableTarget
                            ? `${unavailableTarget} is not available for ticket requests.`
                            : ''}
                    />
                {/if}
            </ModalBody>
            <ModalFooter>
                <AsyncButton
                    color="primary"
                    class="modal-button"
                    click={createRequest}
                    disabled={formInvalid || !ticketRequestTargets?.length}
                >
                    Request ticket
                </AsyncButton>

                <button
                    type="button"
                    class="btn btn-secondary modal-button"
                    onclick={() => (showForm = false)}
                >
                    Close
                </button>
            </ModalFooter>
        </Modal>

        {#if requests}
            <section class="section">
                <div class="section-head">
                    <h2>My requests</h2>
                    <span class="count">{requests.length}</span>
                </div>
                <Panel>
                    {#each visibleRequests as request (request.id)}
                        {@const st = statusStyle(request.status)}
                        <div class="row">
                            <div class="lead">
                                <div class="tile {st.tone}">
                                    <st.icon size={16} />
                                </div>
                                <div class="text">
                                    <div class="target">
                                        {request.targetName}
                                    </div>
                                    {#if request.description}
                                        <div class="sub">
                                            {request.description}
                                        </div>
                                    {/if}
                                    {#if request.denyReason}
                                        <div class="sub denied">
                                            {request.denyReason}
                                        </div>
                                    {/if}
                                </div>
                            </div>
                            <div class="when">
                                Requested
                                <RelativeDate date={request.created} />
                                {#if request.requestedDurationSeconds}
                                    · for
                                    {formatDurationAsHumantime(
                                        request.requestedDurationSeconds,
                                    )}
                                {/if}
                            </div>
                            <span class="pill {st.tone}">{request.status}</span>
                            {#if request.status ===
                                TicketRequestStatus.Approved &&
                                !request.ticketId}
                                <AsyncButton
                                    color="primary"
                                    size="sm"
                                    click={() => activateRequest(request)}
                                >
                                    Activate
                                </AsyncButton>
                            {/if}
                        </div>
                    {:else}
                        <div class="empty">No ticket requests yet</div>
                    {/each}
                    {#if !showAllRequests &&
                        requests.length > REQUEST_PAGE_SIZE}
                        <button
                            type="button"
                            class="show-all"
                            onclick={() => (showAllRequests = true)}
                        >
                            Show all {requests.length} requests
                        </button>
                    {/if}
                </Panel>
            </section>
        {/if}

        {#if tickets}
            <section class="section">
                <div class="section-head">
                    <h2>Active tickets</h2>
                    <span class="count">{tickets.length}</span>
                </div>
                <Panel>
                    {#each tickets as ticket (ticket.id)}
                        {@const expired =
                            ticket.expiry != null &&
                            ticket.expiry.getTime() <= now}
                        <div class="row">
                            <div class="lead">
                                <div class="tile">
                                    <Ticket size={16} />
                                </div>
                                <div class="text">
                                    <div class="target">
                                        {ticket.targetName}
                                    </div>
                                    {#if ticket.description}
                                        <div class="sub">
                                            {ticket.description}
                                        </div>
                                    {/if}
                                </div>
                            </div>
                            <div class="when">
                                {#if ticket.expiry}
                                    {expired ? 'Expired' : 'Expires'}
                                    {#key expired}
                                        <RelativeDate date={ticket.expiry} />
                                    {/key}
                                {:else}
                                    No expiry
                                {/if}
                                {#if ticket.usesLeft != null}
                                    · {ticket.usesLeft}
                                    {ticket.usesLeft === 1 ? 'use' : 'uses'}
                                    left
                                {/if}
                                · created <RelativeDate date={ticket.created} />
                            </div>
                            {#if expired}
                                <span class="pill">Expired</span>
                            {:else}
                                <span class="pill ok">Active</span>
                            {/if}
                            <button
                                type="button"
                                class="btn btn-secondary btn-sm"
                                onclick={() => deleteTicket(ticket)}
                            >
                                {expired ? 'Dismiss' : 'Revoke'}
                            </button>
                        </div>
                    {:else}
                        <div class="empty">No active self-service tickets</div>
                    {/each}
                </Panel>
            </section>
        {/if}
    </Loadable>
</div>

<style lang="scss">
    .page {
        display: flex;
        flex-direction: column;
        gap: 24px;

        :global(.alert) {
            margin: 0;
        }
    }

    .secret {
        display: flex;
        flex-direction: column;
        gap: 12px;
        padding: 18px 20px;
    }

    .notice {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 12px;
        border-radius: 10px;
        background: var(--wg-surface2);
        font-size: 13px;
        line-height: 1.4;

        :global(svg) {
            flex: none;
            color: var(--wg-muted);
        }

        &.warn {
            background: var(--wg-warn-soft);

            :global(svg) {
                color: var(--wg-warn);
            }
        }
    }

    .request-form {
        display: flex;
        flex-direction: column;
        gap: 14px;
    }

    .field {
        display: flex;
        flex-direction: column;
        gap: 6px;
        font: 500 13px var(--wg-sans);
        margin: 0;

        input,
        select {
            height: 40px;
            font-size: 14px;
        }

        .form-text {
            font-weight: 400;
        }

        .invalid {
            color: var(--wg-danger);
        }
    }

    .mono {
        font-family: var(--wg-mono) !important;
    }

    .section {
        display: flex;
        flex-direction: column;
        gap: 12px;
    }

    .section-head {
        display: flex;
        align-items: baseline;
        gap: 8px;

        h2 {
            margin: 0;
            font: 600 15px var(--wg-sans);
        }

        .count {
            font: 400 13px var(--wg-mono);
            color: var(--wg-muted);
        }
    }

    .row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px 20px;
        padding: 14px 18px;
    }

    .lead {
        display: flex;
        align-items: center;
        gap: 12px;
        flex: 1 1 240px;
        min-width: 0;
    }

    .tile {
        width: 36px;
        height: 36px;
        border-radius: 10px;
        background: var(--wg-surface2);
        color: var(--wg-muted);
        display: grid;
        place-items: center;
        flex: none;

        &.warn {
            background: var(--wg-warn-soft);
            color: var(--wg-warn);
        }

        &.ok {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        &.danger {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }

    .text {
        min-width: 0;
    }

    .target {
        font: 600 14px var(--wg-mono);
        overflow-wrap: anywhere;
    }

    .sub {
        font-size: 13px;
        color: var(--wg-muted);
        overflow-wrap: anywhere;

        &.denied {
            color: var(--wg-danger);
        }
    }

    .when {
        font-size: 13px;
        color: var(--wg-muted);
        flex: 1 1 160px;
    }

    .pill {
        font: 600 11px var(--wg-sans);
        padding: 3px 9px;
        border-radius: 99px;
        flex: none;
        background: var(--wg-surface2);
        color: var(--wg-muted);

        &.warn {
            background: var(--wg-warn-soft);
            color: var(--wg-warn);
        }

        &.ok {
            color: var(--wg-ok);
            background: color-mix(in oklch, var(--wg-ok) 14%, transparent);
        }

        &.danger {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }

    .empty {
        padding: 32px 18px;
        text-align: center;
        color: var(--wg-muted);
        font-size: 14px;
    }

    .show-all {
        display: block;
        width: 100%;
        padding: 12px;
        border: 0;
        background: none;
        color: var(--wg-accent-strong);
        font: 500 13px var(--wg-sans);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
        }
    }
</style>
