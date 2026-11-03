<script lang="ts">
    import { BookKey, ChevronRight, Plus } from '@lucide/svelte'
    import { api } from 'admin/lib/api'
    import PermissionGate from 'admin/lib/PermissionGate.svelte'
    import { adminPermissions } from 'admin/lib/store'
    import EmptyState from 'common/EmptyState.svelte'
    import InfoBox from 'common/InfoBox.svelte'
    import ItemList, {
        type LoadOptions,
        type PaginatedResponse,
    } from 'common/ItemList.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { from, map, type Observable } from 'rxjs'
    import { link } from 'svelte-spa-router'
    import ListSurface from '../ui/ListSurface.svelte'
    import StatusPill from '../ui/StatusPill.svelte'

    interface LdapServer {
        id: string
        name: string
        host: string
        port: number
        enabled: boolean
        description: string
    }

    function getLdapServers(
        options: LoadOptions,
    ): Observable<PaginatedResponse<LdapServer>> {
        return from(
            api.getLdapServers({
                search: options.search,
            }),
        ).pipe(
            map(servers => ({
                items: servers,
                offset: 0,
                total: servers.length,
            })),
        )
    }
</script>

<div class="ldap-servers-page">
    <PageHeader
        title="LDAP servers"
        subtitle="Directory services to import users and sync their SSH keys from."
    >
        {#snippet actions()}
            {#if $adminPermissions.configEdit}
                <a
                    class="btn btn-primary"
                    href="/config/ldap-servers/create"
                    use:link
                >
                    <Plus size={16} />
                    Add LDAP server
                </a>
            {/if}
        {/snippet}
    </PageHeader>

    <InfoBox class="mb-3">
        Currently, LDAP can only be used to import users and their SSH keys.
        Warpgate will automatically sync the public keys of Warpgate users that
        are linked to LDAP users.
    </InfoBox>

    <PermissionGate
        perm="configEdit"
        message="You have no permission to manage LDAP servers."
    >
        <ListSurface>
            <ItemList load={getLdapServers} showSearch={true}>
                {#snippet empty()}
                    <EmptyState
                        title="No LDAP servers configured"
                        hint="Connecting to LDAP lets you synchronize users' SSH keys from it"
                    />
                {/snippet}
                {#snippet item(server)}
                    <a
                        class="list-group-item list-group-item-action"
                        href="/config/ldap-servers/{server.id}"
                        use:link
                    >
                        <div class="row-lead">
                            <div class="row-tile">
                                <BookKey size={16} />
                            </div>
                            <div class="row-text">
                                <span class="row-title">{server.name}</span>
                                <span class="row-sub"
                                    >{server.host}:{server.port}</span
                                >
                            </div>
                        </div>
                        {#if server.description}
                            <div class="row-desc description">
                                {server.description}
                            </div>
                        {/if}
                        <div class="row-end">
                            <StatusPill tone={server.enabled ? 'ok' : 'muted'}>
                                {server.enabled ? 'Enabled' : 'Disabled'}
                            </StatusPill>
                            <ChevronRight size={16} />
                        </div>
                    </a>
                {/snippet}
            </ItemList>
        </ListSurface>
    </PermissionGate>
</div>

<style>
    .ldap-servers-page {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }

    .description {
        flex: 1 1 200px;
        min-width: 0;
    }
</style>
