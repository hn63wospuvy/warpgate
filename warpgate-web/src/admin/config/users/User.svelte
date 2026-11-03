<script lang="ts">
    import {
        ArrowLeft,
        ChevronDown,
        Clock,
        Link2,
        ScrollText,
        Unlink,
        UserCheck,
        UserX,
    } from '@lucide/svelte'
    import {
        Alert,
        Button,
        Dropdown,
        DropdownItem,
        DropdownMenu,
        DropdownToggle,
        FormGroup,
        Input,
        Modal,
        ModalBody,
        ModalFooter,
        ModalHeader,
    } from '@sveltestrap/sveltestrap'
    import {
        type AdminRole,
        api,
        type Role,
        type User,
        type UserRoleAssignmentResponse,
    } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import SectionedForm from 'admin/lib/SectionedForm.svelte'
    import { adminPermissions } from 'admin/lib/store'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import { toLocalISO } from 'common/helpers'
    import Loadable from 'common/Loadable.svelte'
    import RateLimitInput from 'common/RateLimitInput.svelte'
    import RelativeDate from 'common/RelativeDate.svelte'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { formatDistanceToNow } from 'date-fns'
    import { serverInfo } from 'gateway/lib/store'
    import { onDestroy, onMount } from 'svelte'
    import { link, replace } from 'svelte-spa-router'
    import AdminRolePermissionsBadge from '../AdminRolePermissionsBadge.svelte'
    import Avatar from '../ui/Avatar.svelte'
    import ChipGroup from '../ui/ChipGroup.svelte'
    import StatusPill from '../ui/StatusPill.svelte'
    import ToggleChip from '../ui/ToggleChip.svelte'
    import AllowedIpRangesEditor from './AllowedIpRangesEditor.svelte'
    import CredentialEditor from './CredentialEditor.svelte'

    interface Props {
        params: { id: string }
    }

    let { params }: Props = $props()

    let error: string | null = $state(null)
    let user: User | undefined = $state()
    let allRoles: Role[] = $state([])
    let userRoles: UserRoleAssignmentResponse[] = $state([])
    let roleIsAllowed: Record<string, boolean> = $state({})

    // Modal states
    let showDisableModal = $state(false)
    let showExpiryModal = $state(false)
    let editingRole: UserRoleAssignmentResponse | null = $state(null)
    let expiryDate: string | null = $state(null)
    let selectedExpiryPreset: string | null = $state(null)

    // Live countdown tick
    let _tick = $state(0)
    let _tickInterval: ReturnType<typeof setInterval> | null = null

    onMount(() => {
        _tickInterval = setInterval(() => {
            _tick++
        }, 60_000)
    })

    onDestroy(() => {
        if (_tickInterval) {
            clearInterval(_tickInterval)
        }
    })

    // Quick expiry preset options
    const expiryPresets = [
        { label: 'Never', value: null },
        { label: 'Custom...', value: 'custom' },
        { label: '4 hours', value: '4h', ms: 4 * 60 * 60 * 1000 },
        { label: '8 hours', value: '8h', ms: 8 * 60 * 60 * 1000 },
        { label: '12 hours', value: '12h', ms: 12 * 60 * 60 * 1000 },
        { label: '1 day', value: '1d', ms: 24 * 60 * 60 * 1000 },
        { label: '3 days', value: '3d', ms: 3 * 24 * 60 * 60 * 1000 },
        { label: '7 days', value: '7d', ms: 7 * 24 * 60 * 60 * 1000 },
        { label: '30 days', value: '30d', ms: 30 * 24 * 60 * 60 * 1000 },
    ]

    function applyPreset(presetValue: string | null) {
        selectedExpiryPreset = presetValue
        if (presetValue === null) {
            expiryDate = null
            return
        }
        const preset = expiryPresets.find(p => p.value === presetValue)
        if (preset?.ms) {
            const newDate = new Date(Date.now() + preset.ms)
            expiryDate = toLocalISO(newDate)
        }
    }

    let allAdminRoles: AdminRole[] = $state([])
    let adminRoleIsAllowed: Record<string, boolean> = $state({})

    const initPromise = init()

    async function init() {
        user = await api.getUser({ id: params.id })
        user.credentialPolicy ??= {}

        allRoles = await api.getRoles()
        userRoles = await api.getUserRoles(user)
        roleIsAllowed = Object.fromEntries(userRoles.map(r => [r.id, true]))
        const allowedRoles = await api.getUserRoles(user)
        roleIsAllowed = Object.fromEntries(allowedRoles.map(r => [r.id, true]))

        allAdminRoles = await api.getAdminRoles()
        const allowedAdmins = await api.getUserAdminRoles({ id: user.id })
        adminRoleIsAllowed = Object.fromEntries(
            allowedAdmins.map(r => [r.id, true]),
        )
    }

    async function update() {
        if (!user) {
            return
        }
        try {
            user = await api.updateUser({
                id: params.id,
                userDataRequest: user,
            })
            error = null
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    /**
     * Flips only the disabled flag, sending the last saved copy of the user so
     * that unsaved edits elsewhere on the page are neither saved nor lost.
     */
    async function setDisabled(disabled: boolean) {
        if (!user) {
            return
        }
        try {
            const saved = await api.getUser({ id: params.id })
            const updated = await api.updateUser({
                id: params.id,
                userDataRequest: { ...saved, disabled },
            })
            user.disabled = updated.disabled
            error = null
        } catch (err) {
            error = await stringifyError(err)
        } finally {
            showDisableModal = false
        }
    }

    async function remove() {
        if (!user) {
            return
        }
        if (confirm(`Delete user ${user.username}?`)) {
            await api.deleteUser(user)
            replace('/config/users')
        }
    }

    async function toggleRole(role: Role) {
        if (!user) {
            return
        }
        // Check if there's an active (non-expired) assignment
        const activeAssignment = userRoles.find(
            r => r.id === role.id && r.isActive,
        )
        // Check if there's an expired assignment
        const expiredAssignment = userRoles.find(
            r => r.id === role.id && r.isExpired,
        )

        if (activeAssignment) {
            await api.deleteUserRole({
                id: user.id,
                roleId: role.id,
            })
            roleIsAllowed = { ...roleIsAllowed, [role.id]: false }
        } else if (expiredAssignment) {
            await api.updateUserRole({
                id: user.id,
                roleId: role.id,
                updateUserRoleRequest: { expiresAt: undefined },
            })
            roleIsAllowed = { ...roleIsAllowed, [role.id]: true }
        } else {
            await api.addUserRole({
                id: user.id,
                roleId: role.id,
            })
            roleIsAllowed = { ...roleIsAllowed, [role.id]: true }
        }

        userRoles = await api.getUserRoles(user)
    }

    function nowLocalISO(): string {
        return toLocalISO(new Date())
    }

    function openExpiryModal(roleAssignment: UserRoleAssignmentResponse) {
        editingRole = roleAssignment
        expiryDate = roleAssignment.expiresAt
            ? toLocalISO(roleAssignment.expiresAt)
            : null
        selectedExpiryPreset = expiryDate ? 'custom' : null
        showExpiryModal = true
    }

    async function saveExpiry() {
        if (!user || !editingRole) {
            return
        }
        try {
            const expiresAt = expiryDate ? new Date(expiryDate) : undefined

            // Validate: expiry must be in the future
            if (expiresAt && expiresAt.getTime() <= Date.now()) {
                error = 'Expiry date must be in the future.'
                return
            }

            if (expiresAt) {
                await api.updateUserRole({
                    id: user.id,
                    roleId: editingRole.id,
                    updateUserRoleRequest: { expiresAt },
                })
            } else {
                await api.updateUserRole({
                    id: user.id,
                    roleId: editingRole.id,
                    updateUserRoleRequest: { expiresAt: undefined },
                })
            }

            showExpiryModal = false
            userRoles = await api.getUserRoles(user)
            error = null
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    function getExpiryStatus(assignment: UserRoleAssignmentResponse): {
        text: string
        class: string
    } {
        // Reference _tick to make this reactive to the interval
        void _tick

        if (assignment.isExpired) {
            return { text: 'Expired', class: 'text-danger' }
        }
        if (!assignment.expiresAt) {
            return { text: 'Permanent', class: 'text-muted' }
        }

        const expiry = new Date(assignment.expiresAt)
        const now = new Date()
        const msUntilExpiry = expiry.getTime() - now.getTime()

        if (msUntilExpiry <= 0) {
            return { text: 'Expired', class: 'text-danger' }
        }

        const totalHours = Math.round(msUntilExpiry / (1000 * 60 * 60))
        const totalDays = Math.round(msUntilExpiry / (1000 * 60 * 60 * 24))

        const text = `Expires in ${formatDistanceToNow(expiry)}`

        const urgencyClass =
            totalHours < 1
                ? 'text-danger'
                : totalDays <= 7
                  ? 'text-warning'
                  : 'text-muted'

        return { text, class: urgencyClass }
    }

    async function toggleAdminRole(role: AdminRole) {
        if (!user) {
            return
        }
        if (adminRoleIsAllowed[role.id]) {
            await api.deleteUserAdminRole({
                id: user.id,
                roleId: role.id,
            })
            adminRoleIsAllowed = { ...adminRoleIsAllowed, [role.id]: false }
        } else {
            await api.addUserAdminRole({
                id: user.id,
                roleId: role.id,
            })
            adminRoleIsAllowed = { ...adminRoleIsAllowed, [role.id]: true }
        }
    }

    async function unlinkFromLdap() {
        try {
            user = await api.unlinkUserFromLdap({ id: params.id })
            error = null
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    async function autoLinkToLdap() {
        try {
            user = await api.autoLinkUserToLdap({ id: params.id })
            error = null
        } catch (err) {
            error = await stringifyError(err)
        }
    }
</script>

<div class="user-page">
    <Loadable promise={initPromise}>
        {#if user}
            <a class="back-link" href="/config/users" use:link>
                <ArrowLeft size={16} />
                Users &amp; roles
            </a>

            <div class="user-head">
                <Avatar name={user.username} size={44} accent />
                <div class="user-head-text">
                    <PageHeader
                        title={user.username}
                        subtitle={[
                            'User',
                            user.email,
                            user.ldapServerId ? 'linked to LDAP' : undefined,
                        ]
                            .filter(Boolean)
                            .join(' · ')}
                    >
                        {#snippet actions()}
                            {#if user?.disabled}
                                <StatusPill
                                    tone="danger"
                                    title="This user cannot sign in"
                                >
                                    Disabled
                                </StatusPill>
                            {/if}
                        {/snippet}
                    </PageHeader>
                </div>
            </div>

            {#if user.disabled}
                <Alert color="warning">
                    This user is disabled and cannot sign in or use any of their
                    credentials, API tokens or tickets.
                </Alert>
            {/if}

            {#if error}
                <Alert color="danger">{error}</Alert>
            {/if}

            <SectionedForm class="user-form">
                <Section id="info" title="General">
                    <div class="general-grid">
                        <FormGroup floating label="Username" class="mb-0">
                            <Input
                                class="mono"
                                bind:value={user.username}
                                disabled={!user.ldapServerId}
                            />
                        </FormGroup>

                        {#if $serverInfo?.hasLdap}
                            <Dropdown class="ldap-dropdown">
                                <DropdownToggle
                                    color="secondary"
                                    class="ldap-toggle"
                                >
                                    {#if user.ldapServerId}
                                        <Link2 size={15} />
                                        Linked to LDAP
                                    {:else}
                                        LDAP
                                    {/if}
                                    <ChevronDown size={14} />
                                </DropdownToggle>
                                <DropdownMenu end>
                                    {#if user.ldapServerId}
                                        <DropdownItem on:click={unlinkFromLdap}>
                                            <Unlink size={14} />
                                            Unlink from LDAP
                                        </DropdownItem>
                                    {:else}
                                        <DropdownItem on:click={autoLinkToLdap}>
                                            <Link2 size={14} />
                                            Auto-link to LDAP
                                        </DropdownItem>
                                    {/if}
                                </DropdownMenu>
                            </Dropdown>
                        {/if}
                    </div>

                    <FormGroup floating label="Description" class="mb-0">
                        <Input bind:value={user.description} />
                    </FormGroup>

                    <FormGroup floating label="Email" class="mb-0">
                        <Input
                            type="email"
                            autocomplete="off"
                            placeholder="alice@example.com"
                            bind:value={user.email}
                        />
                    </FormGroup>
                    {#if user.ldapServerId}
                        <div class="muted">
                            Synced from LDAP when the directory provides one.
                        </div>
                    {/if}
                </Section>

                <Section
                    id="roles"
                    title="Roles"
                    description="Users with a role can reach every target that role allows."
                >
                    <ChipGroup>
                        {#each allRoles as role (role.id)}
                            {@const isActive = userRoles.some(
                                ur => ur.id === role.id && ur.isActive,
                            )}
                            {@const isExpired =
                                !isActive &&
                                userRoles.some(
                                    ur => ur.id === role.id && ur.isExpired,
                                )}
                            <ToggleChip
                                active={isActive}
                                dimmed={isExpired}
                                title={isExpired
                                    ? 'Expired — click to reactivate'
                                    : (role.description ?? undefined)}
                                onclick={() => toggleRole(role)}
                            >
                                {role.name}
                            </ToggleChip>
                        {/each}
                    </ChipGroup>
                    {#if !allRoles.length}
                        <div class="muted">No access roles defined yet.</div>
                    {/if}

                    {#if userRoles.length}
                        <div class="assignments">
                            {#each userRoles as assignment (assignment.id)}
                                {@const expiryStatus =
                                    getExpiryStatus(assignment)}
                                <div
                                    class="assignment"
                                    class:expired={assignment.isExpired}
                                >
                                    <span class="assignment-name"
                                        >{assignment.name}</span
                                    >
                                    {#if assignment.isExpired}
                                        <StatusPill tone="danger">
                                            Expired
                                        </StatusPill>
                                        {#if assignment.expiresAt}
                                            <span class="assignment-meta">
                                                <RelativeDate
                                                    date={assignment.expiresAt}
                                                />
                                            </span>
                                        {/if}
                                    {:else}
                                        <span
                                            class="assignment-meta {expiryStatus.class ===
                                            'text-danger'
                                                ? 'danger'
                                                : expiryStatus.class ===
                                                    'text-warning'
                                                  ? 'warn'
                                                  : ''}"
                                        >
                                            {expiryStatus.text}
                                        </span>
                                        {#if assignment.grantedAt}
                                            <span
                                                class="assignment-meta"
                                                title={new Date(
                                                    assignment.grantedAt,
                                                ).toLocaleString()}
                                            >
                                                · granted
                                                <RelativeDate
                                                    date={new Date(
                                                        assignment.grantedAt,
                                                    )}
                                                />
                                            </span>
                                        {/if}
                                    {/if}
                                    {#if assignment.isActive}
                                        <button
                                            type="button"
                                            class="btn btn-ghost btn-sm ms-auto"
                                            onclick={() =>
                                                openExpiryModal(assignment)}
                                        >
                                            <Clock size={14} />
                                            Expiry
                                        </button>
                                    {/if}
                                </div>
                            {/each}
                        </div>
                    {/if}
                </Section>

                <Section
                    id="admin-roles"
                    title="Admin roles"
                    description="Grant access to this admin UI."
                >
                    <ChipGroup>
                        {#each allAdminRoles as role (role.id)}
                            <ToggleChip
                                active={!!adminRoleIsAllowed[role.id]}
                                disabled={!$adminPermissions.adminRolesManage}
                                title={role.description || undefined}
                                onclick={() => toggleAdminRole(role)}
                            >
                                {role.name}
                            </ToggleChip>
                        {/each}
                    </ChipGroup>
                    {#if !allAdminRoles.length}
                        <div class="muted">No admin roles defined yet.</div>
                    {/if}
                    {#if allAdminRoles.some(r => adminRoleIsAllowed[r.id])}
                        <div class="assignments">
                            {#each allAdminRoles.filter(
                                r => adminRoleIsAllowed[r.id],
                            ) as role (role.id)}
                                <div class="assignment">
                                    <span class="assignment-name"
                                        >{role.name}</span
                                    >
                                    <span class="ms-auto">
                                        <AdminRolePermissionsBadge {role} />
                                    </span>
                                </div>
                            {/each}
                        </div>
                    {/if}
                </Section>

                {#if $adminPermissions.usersEdit && user.credentialPolicy}
                    <Section
                        id="credentials"
                        title="Sign-in methods"
                        description="Credentials this user can authenticate with."
                    >
                        <CredentialEditor
                            userId={user.id}
                            username={user.username}
                            bind:credentialPolicy={user.credentialPolicy}
                            ldapLinked={!!user.ldapServerId}
                        />
                    </Section>
                {/if}

                <Section id="traffic" title="Network">
                    <FormGroup class="mb-0">
                        <label for="rateLimitBytesPerSecond">
                            Global bandwidth limit
                        </label>
                        <RateLimitInput
                            id="rateLimitBytesPerSecond"
                            bind:value={user.rateLimitBytesPerSecond}
                        />
                    </FormGroup>

                    <AllowedIpRangesEditor bind:ranges={user.allowedIpRanges} />
                </Section>
            </SectionedForm>

            <StickyActionBar>
                {#snippet start()}
                    <a
                        href="/log/user/{params.id}"
                        use:link
                        class="btn btn-secondary"
                    >
                        <ScrollText size={15} />
                        Audit log
                    </a>
                {/snippet}

                {#if user.disabled}
                    <AsyncButton
                        color="secondary"
                        click={() => setDisabled(false)}
                        disabled={!$adminPermissions.usersEdit}
                    >
                        <UserCheck size={15} />
                        Enable user
                    </AsyncButton>
                {:else}
                    <Button
                        color="secondary"
                        disabled={!$adminPermissions.usersEdit}
                        on:click={() => (showDisableModal = true)}
                    >
                        <UserX size={15} />
                        Disable user
                    </Button>
                {/if}

                <AsyncButton
                    color="danger"
                    click={remove}
                    disabled={!$adminPermissions.usersDelete}
                >
                    Delete user
                </AsyncButton>

                <AsyncButton
                    color="primary"
                    click={update}
                    disabled={!$adminPermissions.usersEdit}
                >
                    Save changes
                </AsyncButton>
            </StickyActionBar>
        {/if}
    </Loadable>
</div>

<!-- Disable confirmation -->
<Modal
    class="wg-config"
    isOpen={showDisableModal}
    toggle={() => (showDisableModal = false)}
>
    <ModalHeader toggle={() => (showDisableModal = false)}>
        Disable {user?.username}?
    </ModalHeader>
    <ModalBody>
        <p>
            All of this user's active sessions will be ended immediately, on
            every node.
        </p>
        <p class="mb-0">
            Until re-enabled, they can't sign in with any credential, and their
            API tokens and tickets stop working. Nothing is deleted.
        </p>
    </ModalBody>
    <ModalFooter>
        <Button
            class="modal-button"
            color="secondary"
            on:click={() => (showDisableModal = false)}
        >
            Cancel
        </Button>
        <AsyncButton
            color="danger"
            class="modal-button"
            click={() => setDisabled(true)}
        >
            Disable user
        </AsyncButton>
    </ModalFooter>
</Modal>

<!-- Expiry Modal -->
<Modal
    class="wg-config"
    isOpen={showExpiryModal}
    toggle={() => (showExpiryModal = false)}
>
    <ModalHeader toggle={() => (showExpiryModal = false)}>
        Role expiry: {editingRole?.name}
    </ModalHeader>
    <ModalBody>
        <!-- Quick expiry presets -->
        <FormGroup floating label="Expires">
            <Input
                type="select"
                bind:value={selectedExpiryPreset}
                on:change={() => applyPreset(selectedExpiryPreset)}
            >
                {#each expiryPresets as preset (preset.value)}
                    <option value={preset.value}>{preset.label}</option>
                {/each}
            </Input>
        </FormGroup>

        {#if expiryDate !== null}
            <FormGroup floating label="Expires at">
                <Input
                    type="datetime-local"
                    bind:value={expiryDate}
                    min={nowLocalISO()}
                    on:input={() => {
                        selectedExpiryPreset = 'custom'
                    }}
                />
            </FormGroup>
        {/if}

        {#if error}
            <Alert color="danger">
                {error}
            </Alert>
        {/if}
    </ModalBody>
    <ModalFooter>
        <Button
            class="modal-button"
            color="secondary"
            on:click={() => (showExpiryModal = false)}
        >
            Cancel
        </Button>
        <AsyncButton color="primary" class="modal-button" click={saveExpiry}>
            Save
        </AsyncButton>
    </ModalFooter>
</Modal>

<style lang="scss">
    .user-page {
        display: flex;
        flex-direction: column;
        max-width: 780px;
        width: 100%;
        min-width: 0;
    }

    .back-link {
        align-self: flex-start;
        display: inline-flex;
        align-items: center;
        gap: 6px;
        margin-bottom: 0.75rem;
        color: var(--wg-muted);
        font: 500 14px var(--wg-sans);
        text-decoration: none !important;

        &:hover {
            color: var(--wg-text);
        }
    }

    .user-head {
        display: flex;
        align-items: flex-start;
        gap: 14px;

        :global(.avatar) {
            margin-top: 0;
        }
    }

    .user-head-text {
        flex: 1;
        min-width: 0;
    }

    .general-grid {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-end;
        gap: 12px;

        > :global(.form-floating) {
            flex: 1 1 240px;
            min-width: 0;
        }

        :global(.ldap-toggle) {
            height: 40px;
        }
    }

    .muted {
        font-size: 13px;
        color: var(--wg-muted);
    }

    .assignments {
        border: 1px solid var(--wg-line);
        border-radius: 12px;
        overflow: hidden;
    }

    .assignment {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px 10px;
        min-height: 48px;
        padding: 8px 14px;
        border-bottom: 1px solid var(--wg-line);

        &:last-child {
            border-bottom: 0;
        }

        &.expired .assignment-name {
            color: var(--wg-muted);
            text-decoration: line-through;
        }
    }

    .assignment-name {
        font: 500 13px var(--wg-mono);
    }

    .assignment-meta {
        font-size: 12px;
        color: var(--wg-muted);

        &.warn {
            color: var(--wg-warn);
        }

        &.danger {
            color: var(--wg-danger);
        }
    }
</style>
