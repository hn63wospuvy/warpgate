<script lang="ts">
    import { TriangleAlert } from '@lucide/svelte'
    import {
        Alert,
        Button,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import {
        api,
        type Target,
        type TicketAndSecret,
        type User,
    } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import ConnectionInstructions from 'common/ConnectionInstructions.svelte'
    import { stringifyError } from 'common/errors'
    import { handleReauthError } from 'common/reauth'
    import { TargetKind } from 'gateway/lib/api'
    import CommandBlock from 'gateway/targets/CommandBlock.svelte'
    import { firstBy } from 'thenby'

    interface Props {
        isOpen: boolean
        /** Called after a ticket was created, so the list can refresh */
        created?: () => void
    }

    let { isOpen = $bindable(), created }: Props = $props()

    let error: string | null = $state(null)
    let targets: Target[] | undefined = $state()
    let users: User[] | undefined = $state()
    let selectedTarget: Target | undefined = $state()
    let selectedUser: User | undefined = $state()
    let selectedExpiry: string | undefined = $state()
    let selectedNumberOfUses: number | undefined = $state()
    let result: TicketAndSecret | undefined = $state()
    let selectedDescription: string = $state('')

    async function load() {
        ;[targets, users] = await Promise.all([
            api.getTargets(),
            api.getUsers(),
        ])
        targets.sort(firstBy('name'))
        users.sort(firstBy('username'))
        selectedTarget ??= targets[0]
        selectedUser ??= users[0]
    }

    load().catch(async e => {
        error = await stringifyError(e)
    })

    function reset() {
        result = undefined
        error = null
        selectedDescription = ''
        selectedExpiry = undefined
        selectedNumberOfUses = undefined
    }

    function close() {
        isOpen = false
        // Never keep a shown secret around for the next time the modal opens
        reset()
    }

    async function create() {
        if (!selectedTarget || !selectedUser) {
            return
        }
        try {
            result = await api.createTicket({
                createTicketRequest: {
                    userId: selectedUser.id,
                    targetId: selectedTarget.id,
                    expiry: selectedExpiry
                        ? new Date(selectedExpiry)
                        : undefined,
                    numberOfUses: selectedNumberOfUses,
                    description: selectedDescription,
                },
            })
            error = null
            created?.()
        } catch (err) {
            if (await handleReauthError(err)) {
                return
            }
            error = await stringifyError(err)
        }
    }
</script>

<Modal
    class="wg-config"
    {isOpen}
    toggle={close}
    size={result ? 'lg' : undefined}
>
    <ModalHeader toggle={close}>
        {result ? 'Ticket created' : 'New ticket'}
    </ModalHeader>
    {#if result}
        <ModalBody>
            <div class="stack">
                <div class="warning">
                    <TriangleAlert size={16} />
                    Copy the secret now. It won't be shown again.
                </div>

                <CommandBlock
                    label="Ticket secret"
                    value={result.secret}
                    multiline
                />

                {#if selectedTarget && selectedUser}
                    <ConnectionInstructions
                        targetName={selectedTarget.name}
                        targetKind={selectedTarget.options.kind}
                        username={selectedUser.username}
                        targetExternalHost={selectedTarget.options.kind ===
                        'Http'
                            ? selectedTarget.options.externalHost
                            : undefined}
                        ticketSecret={result.secret}
                        targetDefaultDatabaseName={selectedTarget.options
                            .kind === TargetKind.MySql ||
                        selectedTarget.options.kind === TargetKind.Postgres
                            ? selectedTarget.options.defaultDatabaseName
                            : undefined}
                    />
                {/if}

                <div class="summary">
                    {#if result.ticket.expiry}
                        Valid until {result.ticket.expiry.toLocaleString()}
                    {:else}
                        No expiry
                    {/if}
                    ·
                    {#if result.ticket.usesLeft != null}
                        {result.ticket.usesLeft}
                        {result.ticket.usesLeft === 1 ? 'use' : 'uses'}
                    {:else}
                        unlimited uses
                    {/if}
                    · <span class="mono">{result.ticket.target}</span>
                </div>
            </div>
        </ModalBody>
        <ModalFooter>
            <Button
                type="button"
                color="secondary"
                class="modal-button"
                on:click={close}
            >
                Done
            </Button>
        </ModalFooter>
    {:else}
        <ModalBody>
            <div class="stack">
                {#if error}
                    <Alert color="danger" class="mb-0">{error}</Alert>
                {/if}

                <div class="field">
                    <label class="form-label" for="ticket-target">Target</label>
                    <select
                        id="ticket-target"
                        bind:value={selectedTarget}
                        class="form-control mono-input"
                        disabled={!targets}
                    >
                        {#each targets ?? [] as target (target.id)}
                            <option value={target}>{target.name}</option>
                        {/each}
                    </select>
                </div>

                <div class="field">
                    <label class="form-label" for="ticket-user">
                        Authorize as user
                    </label>
                    <select
                        id="ticket-user"
                        bind:value={selectedUser}
                        class="form-control mono-input"
                        disabled={!users}
                    >
                        {#each users ?? [] as user (user.id)}
                            <option value={user}>{user.username}</option>
                        {/each}
                    </select>
                </div>

                <div class="field">
                    <label class="form-label" for="ticket-description">
                        Description
                    </label>
                    <input
                        id="ticket-description"
                        type="text"
                        bind:value={selectedDescription}
                        class="form-control"
                        placeholder="Optional, e.g. why this ticket exists"
                    >
                </div>

                <div class="grid">
                    <div class="field">
                        <label class="form-label" for="ticket-expiry">
                            Expires at
                        </label>
                        <input
                            id="ticket-expiry"
                            type="datetime-local"
                            bind:value={selectedExpiry}
                            class="form-control"
                        >
                    </div>
                    <div class="field">
                        <label class="form-label" for="ticket-uses">
                            Max uses
                        </label>
                        <input
                            id="ticket-uses"
                            type="number"
                            min="1"
                            bind:value={selectedNumberOfUses}
                            class="form-control mono-input"
                            placeholder="Unlimited"
                        >
                    </div>
                </div>
            </div>
        </ModalBody>
        <ModalFooter>
            <Button
                type="button"
                color="secondary"
                class="modal-button"
                on:click={close}
            >
                Cancel
            </Button>
            <AsyncButton
                color="primary"
                class="modal-button"
                click={create}
                disabled={!selectedTarget || !selectedUser}
            >
                Create ticket
            </AsyncButton>
        </ModalFooter>
    {/if}
</Modal>

<style lang="scss">
    .stack {
        display: flex;
        flex-direction: column;
        gap: 14px;
        min-width: 0;
    }

    .field {
        display: flex;
        flex-direction: column;
        gap: 6px;
        min-width: 0;

        :global(.form-label) {
            margin: 0;
        }
    }

    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
        gap: 12px;
    }

    .warning {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 12px;
        border-radius: 10px;
        background: var(--wg-warn-soft);
        color: var(--wg-text);
        font-size: 13px;
        line-height: 1.4;

        :global(svg) {
            color: var(--wg-warn);
            flex: none;
        }
    }

    .summary {
        font-size: 13px;
        color: var(--wg-muted);
    }

    .mono {
        font-family: var(--wg-mono);
    }
</style>
