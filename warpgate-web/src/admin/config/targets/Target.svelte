<script lang="ts">
    import { ArrowLeft, BookOpen, MonitorPlay, PlugZap } from '@lucide/svelte'
    import {
        Alert,
        Button,
        FormGroup,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import ChipGroup from 'admin/config/ui/ChipGroup.svelte'
    import ToggleChip from 'admin/config/ui/ToggleChip.svelte'
    import {
        api,
        type Role,
        type Target,
        type TargetGroup,
    } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import SectionedForm from 'admin/lib/SectionedForm.svelte'
    import { adminPermissions } from 'admin/lib/store'
    import AsyncButton from 'common/AsyncButton.svelte'
    import ConnectionInstructions from 'common/ConnectionInstructions.svelte'
    import DurationInput from 'common/DurationInput.svelte'
    import { stringifyError } from 'common/errors'
    import Loadable from 'common/Loadable.svelte'
    import RateLimitInput from 'common/RateLimitInput.svelte'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { TargetKind } from 'gateway/lib/api'
    import { serverInfo } from 'gateway/lib/store'
    import {
        openWebDesktopSession,
        openWebSshSession,
    } from 'gateway/lib/webSessions'
    import { link, replace } from 'svelte-spa-router'
    import TargetDbOptions from './db/Options.svelte'
    import FieldGrid from './FieldGrid.svelte'
    import TargetHttpOptions from './http/Options.svelte'
    import TargetKubernetesOptions from './kubernetes/Options.svelte'
    import ProtocolDocs from './ProtocolDocs.svelte'
    import TargetRdpOptions from './rdp/Options.svelte'
    import TargetSshOptions from './ssh/Options.svelte'
    import TargetVncOptions from './vnc/Options.svelte'

    interface Props {
        params: { id: string }
    }

    const { params }: Props = $props()

    let error: string | undefined = $state()
    let selectedUsername: string | undefined = $state($serverInfo?.username)
    let target: Target | undefined = $state()
    let roleIsAllowed: Record<string, boolean> = $state({})
    let connectionsInstructionsModalOpen = $state(false)
    let groups: TargetGroup[] = $state([])
    let loadRolesPromise: Promise<Role[]> = $state(Promise.resolve([]))
    let sshOptions: TargetSshOptions | undefined = $state()

    const initPromise = init()

    async function init() {
        ;[target, groups] = await Promise.all([
            api.getTarget({ id: params.id }),
            api.listTargetGroups(),
        ])
        loadRolesPromise = loadRoles()
        return target
    }

    async function loadRoles() {
        if (!target) return []
        const allRoles = await api.getRoles()
        const allowedRoles = await api.getTargetRoles(target)
        roleIsAllowed = Object.fromEntries(allowedRoles.map(r => [r.id, true]))
        return allRoles
    }

    async function update() {
        if (!target) return
        try {
            if (target.options.kind === 'Http') {
                target.options.externalHost =
                    target.options.externalHost || undefined
            }
            target = await api.updateTarget({
                id: params.id,
                targetDataRequest: target,
            })
            error = undefined
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    async function remove() {
        if (!target) return
        if (confirm(`Delete target ${target.name}?`)) {
            await api.deleteTarget(target)
            replace('/config/targets')
        }
    }

    async function connect() {
        if (!target) return
        try {
            if (target.options.kind === 'Ssh') {
                await openWebSshSession(target.id)
            } else {
                await openWebDesktopSession(target.id)
            }
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    async function testConnection() {
        document
            .getElementById('connection-heading')
            ?.scrollIntoView({ behavior: 'smooth', block: 'start' })
        await sshOptions?.checkHostKey()
    }

    async function toggleRole(role: Role) {
        if (!target) return
        if (roleIsAllowed[role.id]) {
            await api.deleteTargetRole({
                id: target.id,
                roleId: role.id,
            })
            roleIsAllowed = { ...roleIsAllowed, [role.id]: false }
        } else {
            await api.addTargetRole({
                id: target.id,
                roleId: role.id,
            })
            roleIsAllowed = { ...roleIsAllowed, [role.id]: true }
        }
    }

    function usernameHint(t: Target): string | undefined {
        const example = `${$serverInfo?.username ?? 'alice'}:${t.name || 'target'}`
        if (t.options.kind === TargetKind.Ssh) {
            return `Used in SSH usernames, e.g. ${example}`
        }
        if (
            t.options.kind === TargetKind.MySql ||
            t.options.kind === TargetKind.Postgres
        ) {
            return `Used in database usernames, e.g. ${example}`
        }
        return undefined
    }
</script>

<Loadable promise={initPromise} bind:value={target}>
    {#snippet children(target)}
        <Modal
            class="wg-config"
            isOpen={connectionsInstructionsModalOpen}
            toggle={() => (connectionsInstructionsModalOpen = false)}
            size="lg"
        >
            <ModalHeader>Access instructions</ModalHeader>
            <ModalBody>
                {#if target.options.kind === 'Ssh' ||
                    target.options.kind === 'MySql' ||
                    target.options.kind === 'Postgres' ||
                    target.options.kind === 'Kubernetes'}
                    <Loadable promise={api.getUsers()}>
                        {#snippet children(users)}
                            <FormGroup floating label="Select a user">
                                <select
                                    bind:value={selectedUsername}
                                    class="form-control"
                                >
                                    {#each users as user (user.id)}
                                        <option value={user.username}>
                                            {user.username}
                                        </option>
                                    {/each}
                                </select>
                            </FormGroup>
                        {/snippet}
                    </Loadable>
                {/if}

                {#key connectionsInstructionsModalOpen}<!-- regenerate examples when modal opens -->
                    <ConnectionInstructions
                        targetName={target.name}
                        username={selectedUsername}
                        targetKind={target.options.kind}
                        targetExternalHost={target.options.kind ===
                        TargetKind.Http
                            ? target.options.externalHost
                            : undefined}
                        targetDefaultDatabaseName={target.options.kind ===
                            TargetKind.MySql ||
                        target.options.kind === TargetKind.Postgres
                            ? target.options.defaultDatabaseName
                            : undefined}
                    />
                {/key}
            </ModalBody>
            <ModalFooter>
                <Button
                    color="secondary"
                    class="modal-button"
                    block
                    on:click={() => (connectionsInstructionsModalOpen = false)}
                >
                    Close
                </Button>
            </ModalFooter>
        </Modal>

        <div class="target-page">
            <div class="main-col">
                <div class="header">
                    <PageHeader
                        title={target.name}
                        subtitle="Changes apply to new sessions. Existing sessions are not interrupted."
                    >
                        {#snippet back()}
                            <a href="/config/targets" use:link>
                                <ArrowLeft size={16} />
                                Target configuration
                            </a>
                        {/snippet}
                        <div class="kind">
                            <KindBadge kind={target.options.kind} />
                        </div>
                    </PageHeader>
                </div>

                <SectionedForm>
                    <Section id="general" title="General">
                        <FieldGrid min={220}>
                            <FormGroup floating label="Name">
                                <Input
                                    class="form-control mono"
                                    bind:value={target.name}
                                />
                                {#if usernameHint(target)}
                                    <small class="form-text">
                                        {usernameHint(target)}
                                    </small>
                                {/if}
                            </FormGroup>

                            {#if groups.length > 0}
                                <FormGroup floating label="Group">
                                    <select
                                        class="form-control"
                                        bind:value={target.groupId}
                                    >
                                        <option value={undefined}>
                                            No group
                                        </option>
                                        {#each groups as group (group.id)}
                                            <option value={group.id}>
                                                {group.name}
                                            </option>
                                        {/each}
                                    </select>
                                </FormGroup>
                            {/if}
                        </FieldGrid>

                        <FormGroup floating label="Description" class="mb-0">
                            <Input bind:value={target.description} />
                        </FormGroup>
                    </Section>

                    {#if target.options.kind === 'Ssh'}
                        <TargetSshOptions
                            bind:this={sshOptions}
                            id={target.id}
                            name={target.name}
                            options={target.options}
                        />
                    {/if}

                    {#if target.options.kind === 'Vnc'}
                        <TargetVncOptions
                            id={target.id}
                            name={target.name}
                            bind:options={target.options}
                        />
                    {/if}

                    {#if target.options.kind === 'Rdp'}
                        <TargetRdpOptions
                            id={target.id}
                            name={target.name}
                            bind:options={target.options}
                        />
                    {/if}

                    {#if target.options.kind === 'Http'}
                        <TargetHttpOptions options={target.options} />
                    {/if}

                    {#if target.options.kind === 'MySql' ||
                        target.options.kind === 'Postgres'}
                        <TargetDbOptions
                            id={target.id}
                            name={target.name}
                            options={target.options}
                        />
                    {/if}

                    {#if target.options.kind === 'Kubernetes'}
                        <TargetKubernetesOptions
                            id={target.id}
                            name={target.name}
                            options={target.options}
                        />
                    {/if}

                    <Section
                        id="roles"
                        title="Who can access"
                        description="Users with any of these roles see this target."
                    >
                        <Loadable promise={loadRolesPromise}>
                            {#snippet children(roles)}
                                {#if roles.length}
                                    <ChipGroup>
                                        {#each roles as role (role.id)}
                                            <ToggleChip
                                                active={!!roleIsAllowed[
                                                    role.id
                                                ]}
                                                disabled={!$adminPermissions.targetsEdit}
                                                title={role.description ||
                                                    undefined}
                                                onclick={() => toggleRole(role)}
                                            >
                                                {role.name}
                                            </ToggleChip>
                                        {/each}
                                    </ChipGroup>
                                {:else}
                                    <div class="muted-note">
                                        No roles exist yet.
                                        <a href="/config/access-roles" use:link
                                            >Create a role</a
                                        >
                                        to grant access.
                                    </div>
                                {/if}
                            {/snippet}
                        </Loadable>
                    </Section>

                    <Section id="network" title="Network">
                        <FormGroup class="mb-0">
                            <label for="rateLimitBytesPerSecond">
                                Global bandwidth limit
                            </label>
                            <RateLimitInput
                                id="rateLimitBytesPerSecond"
                                bind:value={target.rateLimitBytesPerSecond}
                            />
                        </FormGroup>
                    </Section>

                    {#if target.options.kind === 'MySql' ||
                        target.options.kind === 'Postgres'}
                        <Section id="advanced" title="Advanced">
                            {#if target.options.kind === 'Postgres'}
                                <FormGroup
                                    floating
                                    label="Protocol version"
                                    class="mb-0"
                                >
                                    <select
                                        class="form-control"
                                        bind:value={target.options
                                            .protocolVersion}
                                    >
                                        <option value="3.2">3.2</option>
                                        <option value="3.0">3.0</option>
                                    </select>
                                    <small class="form-text">
                                        Postgres protocol version for the target
                                        connection. You might have to choose 3.0
                                        here for some non-compliant Postgres
                                        proxies that do not implement automatic
                                        version negotiation.
                                    </small>
                                </FormGroup>

                                <FormGroup
                                    floating
                                    label="Idle timeout"
                                    class="mb-0"
                                >
                                    <input
                                        class="form-control mono"
                                        type="text"
                                        placeholder="10m"
                                        bind:value={target.options.idleTimeout}
                                        title="Human-readable duration (e.g., '30m', '1h', '2h30m'). Default: 10m"
                                    >
                                    <small class="form-text">
                                        How long an authenticated session can
                                        remain idle before requiring
                                        re-authentication. Examples: 30m, 1h,
                                        2h30m. Leave empty for default (10m).
                                    </small>
                                </FormGroup>
                            {/if}

                            <FormGroup
                                floating
                                label="Default database name for connection examples"
                                class="mb-0"
                            >
                                <input
                                    class="form-control mono"
                                    type="text"
                                    placeholder="database-name"
                                    bind:value={target.options
                                        .defaultDatabaseName}
                                >
                                <small class="form-text">
                                    Default database name used in connection
                                    examples. This is only for display purposes
                                    and does not restrict which databases users
                                    can access. Leave empty to use the global
                                    default.
                                </small>
                            </FormGroup>
                        </Section>
                    {/if}

                    <Section id="access-control" title="Access control">
                        <div>
                            <Input
                                id="requireApproval"
                                type="switch"
                                label="Require administrator approval for each connection"
                                on:change={() => {
                                    target.requireApproval =
                                        !target.requireApproval
                                    update()
                                }}
                                checked={target.requireApproval}
                            />
                            <small class="form-text d-block">
                                Sessions are held after authentication —
                                including ticket connections — until an
                                administrator approves them. HTTP and Kubernetes
                                requests are refused with a retryable response
                                until then.
                            </small>
                        </div>
                    </Section>

                    {#if $serverInfo?.ticketSelfServiceEnabled}
                        <Section
                            id="self-service-tickets"
                            title="Self-service tickets"
                        >
                            <div class="switches">
                                <Input
                                    id="ticketRequestsDisabled"
                                    type="switch"
                                    label="Disable ticket requests for this target"
                                    on:change={() => {
                                        target.ticketRequestsDisabled =
                                            !target.ticketRequestsDisabled
                                        update()
                                    }}
                                    checked={target.ticketRequestsDisabled}
                                />

                                <Input
                                    id="ticketRequireApproval"
                                    type="switch"
                                    label="Always require admin approval"
                                    on:change={() => {
                                        target.ticketRequireApproval =
                                            !target.ticketRequireApproval
                                        update()
                                    }}
                                    checked={target.ticketRequireApproval}
                                />
                            </div>

                            <FieldGrid min={220}>
                                <div>
                                    <DurationInput
                                        label="Max self-service ticket duration"
                                        seconds={target.ticketMaxDurationSeconds}
                                        onChange={v => {
                                            target.ticketMaxDurationSeconds = v
                                            update()
                                        }}
                                        class="mb-1"
                                    />
                                    <small class="form-text d-block">
                                        Examples: 30m, 8h, 1d. Leave empty to
                                        use the global default.
                                    </small>
                                </div>

                                <FormGroup floating label="Max uses per ticket">
                                    <input
                                        type="number"
                                        min="1"
                                        class="form-control mono"
                                        value={target.ticketMaxUses ?? ''}
                                        onchange={e => {
                                            const v = parseInt(
                                                e.currentTarget.value,
                                                10,
                                            )
                                            target.ticketMaxUses = Number.isNaN(
                                                v,
                                            )
                                                ? undefined
                                                : v
                                            update()
                                        }}
                                    >
                                    <small class="form-text">
                                        Leave empty to use the global default.
                                    </small>
                                </FormGroup>
                            </FieldGrid>
                        </Section>
                    {/if}
                </SectionedForm>

                {#if error}
                    <Alert color="danger" class="mb-3">{error}</Alert>
                {/if}

                <StickyActionBar>
                    {#snippet start()}
                        {#if ($serverInfo?.webClientsEnabled ?? true) &&
                            (target.options.kind === 'Ssh' ||
                                target.options.kind === 'Rdp' ||
                                target.options.kind === 'Vnc')}
                            <AsyncButton color="secondary" click={connect}>
                                <MonitorPlay size={15} />
                                <span class="action-label">Connect</span>
                            </AsyncButton>
                        {/if}
                        <Button
                            color="secondary"
                            onclick={() => {
                                connectionsInstructionsModalOpen = true
                            }}
                        >
                            <BookOpen size={15} />
                            <span class="action-label">
                                <span class="label-long"
                                    >Access instructions</span
                                >
                                <span class="label-short">Instructions</span>
                            </span>
                        </Button>
                        {#if target.options.kind === 'Ssh' &&
                            $adminPermissions.targetsEdit}
                            <AsyncButton
                                color="secondary"
                                click={testConnection}
                            >
                                <PlugZap size={15} />
                                <span class="action-label"
                                    >Test connection</span
                                >
                            </AsyncButton>
                        {/if}
                    {/snippet}

                    <AsyncButton
                        color="danger"
                        click={remove}
                        disabled={!$adminPermissions.targetsDelete}
                    >
                        Remove
                    </AsyncButton>

                    <AsyncButton
                        color="primary"
                        click={update}
                        disabled={!$adminPermissions.targetsEdit}
                    >
                        Save changes
                    </AsyncButton>
                </StickyActionBar>
            </div>

            <aside class="docs-col">
                <ProtocolDocs kind={target.options.kind} />
            </aside>
        </div>
    {/snippet}
</Loadable>

<style lang="scss">
    .target-page {
        display: grid;
        grid-template-columns: minmax(0, 780px) minmax(200px, 260px);
        gap: 28px;
        align-items: start;

        @media (max-width: 1240px) {
            grid-template-columns: minmax(0, 780px);
        }
    }

    .main-col {
        min-width: 0;
        display: flex;
        flex-direction: column;
    }

    .docs-col {
        min-width: 0;
        position: sticky;
        top: calc(var(--wg-topbar-height, 60px) + 16px);

        @media (max-width: 1240px) {
            position: static;
            margin-top: 8px;
        }
    }

    .header :global(h1) {
        font-family: var(--wg-mono);
        font-size: 26px;
    }

    .kind {
        margin-top: 4px;
    }

    .muted-note {
        font-size: 14px;
        color: var(--wg-muted);
    }

    .switches {
        display: flex;
        flex-direction: column;
        gap: 6px;

        :global(.form-check) {
            margin-bottom: 0;
        }
    }

    .label-short {
        display: none;
    }

    @media (max-width: 480px) {
        .label-long {
            display: none;
        }

        .label-short {
            display: inline;
        }
    }

    /* Phones: secondary actions become icon-only so the sticky bar stays one row.
       The label stays in the accessibility tree as the button's name. */
    @media (max-width: 640px) {
        .action-label {
            position: absolute;
            width: 1px;
            height: 1px;
            overflow: hidden;
            clip: rect(0 0 0 0);
            white-space: nowrap;
        }
    }
</style>
