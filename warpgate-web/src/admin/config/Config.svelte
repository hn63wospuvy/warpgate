<script lang="ts">
    import {
        BookKey,
        FolderTree,
        KeyRound,
        Ruler,
        Server,
        SlidersHorizontal,
        Sparkles,
        Ticket,
        Users,
        Vault,
    } from '@lucide/svelte'
    import NavListItem from 'common/NavListItem.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { serverInfo } from 'gateway/lib/store'
    import { router } from 'svelte-spa-router'
    import { wrap } from 'svelte-spa-router/wrap'
    import SidebarNavContainer from './SidebarNavContainer.svelte'
    import './ui/forms.scss'

    const isIndex = $derived(/^\/config\/?$/.test(router.location))

    const routes = {
        '/targets/create/:kind': wrap({
            asyncComponent: () => import('./targets/CreateTarget.svelte'),
        }),
        '/targets/create': wrap({
            asyncComponent: () => import('./targets/ChooseTargetKind.svelte'),
        }),
        '/targets/:id': wrap({
            asyncComponent: () => import('./targets/Target.svelte'),
        }),
        '/access-roles/create': wrap({
            asyncComponent: () => import('./CreateRole.svelte'),
        }),
        '/access-roles/:id': wrap({
            asyncComponent: () => import('./AccessRole.svelte'),
        }),
        '/admin-roles/create': wrap({
            asyncComponent: () => import('./CreateAdminRole.svelte'),
        }),
        '/admin-roles/:id': wrap({
            asyncComponent: () => import('./AdminRole.svelte'),
        }),
        '/users/create': wrap({
            asyncComponent: () => import('./CreateUser.svelte'),
        }),
        '/users/:id': wrap({
            asyncComponent: () => import('./users/User.svelte'),
        }),
        '/users': wrap({
            asyncComponent: () => import('./UsersAndRoles.svelte'),
            props: { tab: 'users' },
        }),
        '/parameters': wrap({
            asyncComponent: () => import('./Parameters.svelte'),
        }),
        '/policies': wrap({
            asyncComponent: () => import('./Policies.svelte'),
        }),
        '/access-roles': wrap({
            asyncComponent: () => import('./UsersAndRoles.svelte'),
            props: { tab: 'roles' },
        }),
        '/admin-roles': wrap({
            asyncComponent: () => import('./UsersAndRoles.svelte'),
            props: { tab: 'admin-roles' },
        }),
        '/targets': wrap({
            asyncComponent: () => import('./targets/Targets.svelte'),
        }),
        '/ssh': wrap({
            asyncComponent: () => import('./SSHKeys.svelte'),
        }),
        '/tickets': wrap({
            asyncComponent: () => import('./Tickets.svelte'),
        }),
        '/tickets/create': wrap({
            asyncComponent: () => import('./CreateTicket.svelte'),
        }),
        '/ldap-servers': wrap({
            asyncComponent: () => import('./ldap/LdapServers.svelte'),
        }),
        '/ldap-servers/create': wrap({
            asyncComponent: () => import('./ldap/CreateLdapServer.svelte'),
        }),
        '/ldap-servers/:id': wrap({
            asyncComponent: () => import('./ldap/LdapServer.svelte'),
        }),
        '/ldap-servers/:id/users': wrap({
            asyncComponent: () => import('./ldap/LdapUserBrowser.svelte'),
        }),
        '/ai': wrap({
            asyncComponent: () => import('./ai/AiAssistant.svelte'),
        }),
        '/secret-backends': wrap({
            asyncComponent: () =>
                import('./secret-backends/SecretBackends.svelte'),
        }),
        '/target-groups/create': wrap({
            asyncComponent: () =>
                import('./target-groups/CreateTargetGroup.svelte'),
        }),
        '/target-groups/:id': wrap({
            asyncComponent: () => import('./target-groups/TargetGroup.svelte'),
        }),
        '/target-groups': wrap({
            asyncComponent: () => import('./target-groups/TargetGroups.svelte'),
        }),
    }
</script>

<div class="wg-config">
    {#if isIndex}
        <PageHeader
            title="Configuration"
            subtitle="Targets, people, credentials and instance-wide settings."
        />
    {/if}

    <SidebarNavContainer {routes} prefix="/config">
        {#snippet navItems(sidebarMode)}
            <NavListItem
                title="Targets"
                description="Servers, databases and web apps behind Warpgate"
                href="/config/targets"
                icon={Server}
                small={sidebarMode}
            />

            <NavListItem
                title="Target groups"
                description="Organize targets into groups"
                href="/config/target-groups"
                icon={FolderTree}
                small={sidebarMode}
            />

            <NavListItem
                title="Users & roles"
                description="Accounts, credentials, access roles and admin roles"
                href="/config/users"
                icon={Users}
                small={sidebarMode}
            />

            <NavListItem
                title="Tickets"
                description={$serverInfo?.ticketSelfServiceEnabled
                    ? 'Access credentials — users can request tickets from their profile'
                    : 'Temporary access to one target'}
                href="/config/tickets"
                icon={Ticket}
                small={sidebarMode}
            />

            <NavListItem
                title="SSH keys"
                description="Own keys and known hosts"
                href="/config/ssh"
                icon={KeyRound}
                small={sidebarMode}
            />

            <NavListItem
                title="Policies"
                description="Edit auth policies"
                href="/config/policies"
                icon={Ruler}
                small={sidebarMode}
            />

            <NavListItem
                title="Global parameters"
                description="Change instance-wide settings"
                href="/config/parameters"
                icon={SlidersHorizontal}
                small={sidebarMode}
            />

            <NavListItem
                title="LDAP servers"
                description="Connect to directory services"
                href="/config/ldap-servers"
                icon={BookKey}
                small={sidebarMode}
            />

            <NavListItem
                title="Secret backends"
                description="Vault / OpenBao connections"
                href="/config/secret-backends"
                icon={Vault}
                small={sidebarMode}
            />

            <NavListItem
                title="AI assistant"
                description="AI providers for the web SSH terminal"
                href="/config/ai"
                icon={Sparkles}
                small={sidebarMode}
            />
        {/snippet}
    </SidebarNavContainer>
</div>

<style>
    .wg-config {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }
</style>
