<script lang="ts">
    import {
        api,
        type LdapServerResponse,
        type User,
        type UserRoleAssignmentResponse,
    } from 'admin/lib/api'
    import EmptyState from 'common/EmptyState.svelte'
    import ItemList, {
        type LoadOptions,
        type PaginatedResponse,
    } from 'common/ItemList.svelte'
    import { compare as naturalCompareFactory } from 'natural-orderby'
    import { from, map, type Observable } from 'rxjs'
    import ListSurface from '../ui/ListSurface.svelte'
    import { memoAsync } from '../ui/memo'
    import UserRow from './UserRow.svelte'

    let ldapServers = $state<LdapServerResponse[]>([])
    let lockedUsernames = $state<Set<string>>(new Set())

    // Per-row role lookups, cached for the lifetime of this list
    const loadRoles = memoAsync<string, UserRoleAssignmentResponse[]>(
        id => api.getUserRoles({ id }),
        [],
    )

    function getUsers(
        options: LoadOptions,
    ): Observable<PaginatedResponse<User>> {
        return from(
            api.getUsers({
                search: options.search,
            }),
        ).pipe(
            map(users => {
                // Disabled accounts sink to the bottom of the list
                const sorted = users.sort(
                    (a, b) =>
                        Number(a.disabled) - Number(b.disabled) ||
                        naturalCompareFactory()(
                            a.username.toLowerCase(),
                            b.username.toLowerCase(),
                        ),
                )

                return {
                    items: sorted,
                    offset: 0,
                    total: sorted.length,
                }
            }),
        )
    }

    api.getLdapServers()
        .then(servers => {
            ldapServers = servers
        })
        .catch(() => undefined)

    // Accounts locked by login protection get a "Locked" status pill
    api.listLockedUsers()
        .then(locked => {
            lockedUsernames = new Set(locked.map(l => l.username))
        })
        .catch(() => undefined)
</script>

<ListSurface>
    <ItemList load={getUsers} showSearch={true} virtual>
        {#snippet item(user)}
            <UserRow
                {user}
                ldapServer={ldapServers.find(s => s.id === user.ldapServerId)}
                locked={lockedUsernames.has(user.username)}
                {loadRoles}
            />
        {/snippet}
        {#snippet empty()}
            <EmptyState
                title="No users yet"
                hint="Users sign in to Warpgate and get access to targets through their roles"
            />
        {/snippet}
    </ItemList>
</ListSurface>
