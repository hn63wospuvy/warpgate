<script lang="ts">
    import { ChevronDown, Plus } from '@lucide/svelte'
    import {
        Dropdown,
        DropdownItem,
        DropdownMenu,
        DropdownToggle,
    } from '@sveltestrap/sveltestrap'
    import { api, type LdapServerResponse } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link, push } from 'svelte-spa-router'
    import AccessRoles from './AccessRoles.svelte'
    import AdminRoles from './AdminRoles.svelte'
    import Segmented from './ui/Segmented.svelte'
    import Users from './users/Users.svelte'

    type Tab = 'users' | 'roles' | 'admin-roles'

    interface Props {
        tab: Tab
    }

    const { tab }: Props = $props()

    const ROUTES: Record<Tab, string> = {
        users: '/config/users',
        roles: '/config/access-roles',
        'admin-roles': '/config/admin-roles',
    }

    let userCount = $state<number>()
    let roleCount = $state<number>()
    let adminRoleCount = $state<number>()
    let ldapServers = $state<LdapServerResponse[]>([])

    api.getUsers()
        .then(users => (userCount = users.length))
        .catch(() => undefined)
    api.getRoles()
        .then(roles => (roleCount = roles.length))
        .catch(() => undefined)
    if ($adminPermissions.adminRolesManage) {
        api.getAdminRoles()
            .then(roles => (adminRoleCount = roles.length))
            .catch(() => undefined)
    }
    api.getLdapServers()
        .then(servers => (ldapServers = servers))
        .catch(() => undefined)

    const tabs = $derived([
        { value: 'users' as Tab, label: 'Users', count: userCount },
        { value: 'roles' as Tab, label: 'Roles', count: roleCount },
        ...($adminPermissions.adminRolesManage || tab === 'admin-roles'
            ? [
                  {
                      value: 'admin-roles' as Tab,
                      label: 'Admin roles',
                      count: adminRoleCount,
                  },
              ]
            : []),
    ])
</script>

<div class="users-roles">
    <PageHeader
        title="Users & roles"
        subtitle="People sign in as users. Roles decide which targets they can reach."
    >
        {#snippet actions()}
            {#if tab === 'users'}
                {#if ldapServers.length > 0 && $adminPermissions.usersCreate}
                    <Dropdown>
                        <DropdownToggle color="secondary">
                            Add from LDAP
                            <ChevronDown size={14} />
                        </DropdownToggle>
                        <DropdownMenu end>
                            {#each ldapServers as server (server.id)}
                                <DropdownItem
                                    onclick={() => {
                                        push(
                                            `/config/ldap-servers/${server.id}/users`,
                                        )
                                    }}
                                >
                                    {server.name}
                                </DropdownItem>
                            {/each}
                        </DropdownMenu>
                    </Dropdown>
                {/if}
                <a
                    class="btn btn-primary"
                    href="/config/users/create"
                    class:disabled={!$adminPermissions.usersCreate}
                    use:link
                >
                    <Plus size={16} />
                    Add user
                </a>
            {:else if tab === 'roles'}
                <a
                    class="btn btn-primary"
                    href="/config/access-roles/create"
                    class:disabled={!$adminPermissions.accessRolesCreate}
                    use:link
                >
                    <Plus size={16} />
                    Add role
                </a>
            {:else if $adminPermissions.adminRolesManage}
                <a
                    class="btn btn-primary"
                    href="/config/admin-roles/create"
                    use:link
                >
                    <Plus size={16} />
                    Add admin role
                </a>
            {/if}
        {/snippet}
    </PageHeader>

    <Segmented
        options={tabs}
        value={tab}
        ariaLabel="Users and roles"
        onchange={value => push(ROUTES[value])}
    />

    {#if tab === 'users'}
        <Users />
    {:else if tab === 'roles'}
        <AccessRoles />
    {:else}
        <AdminRoles />
    {/if}
</div>

<style lang="scss">
    .users-roles {
        display: flex;
        flex-direction: column;
        gap: 16px;
        min-width: 0;

        // PageHeader brings its own bottom margin; the column gap spaces it here
        > :global(.page-header) {
            margin-bottom: 0;
        }
    }
</style>
