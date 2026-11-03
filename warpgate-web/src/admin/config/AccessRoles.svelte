<script lang="ts">
    import { api, type Role, type Target, type User } from 'admin/lib/api'
    import EmptyState from 'common/EmptyState.svelte'
    import ItemList, {
        type LoadOptions,
        type PaginatedResponse,
    } from 'common/ItemList.svelte'
    import { compare as naturalCompareFactory } from 'natural-orderby'
    import { from, map, type Observable } from 'rxjs'
    import RoleRow from './RoleRow.svelte'
    import ListSurface from './ui/ListSurface.svelte'
    import { memoAsync } from './ui/memo'

    const loadUsers = memoAsync<string, User[] | undefined>(
        id => api.getRoleUsers({ id }),
        undefined,
    )
    const loadTargets = memoAsync<string, Target[] | undefined>(
        id => api.getRoleTargets({ id }),
        undefined,
    )

    function getRoles(
        options: LoadOptions,
    ): Observable<PaginatedResponse<Role>> {
        return from(
            api.getRoles({
                search: options.search,
            }),
        ).pipe(
            map(roles => {
                const sorted = roles.sort((a, b) =>
                    naturalCompareFactory()(
                        a.name.toLowerCase(),
                        b.name.toLowerCase(),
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
</script>

<ListSurface>
    <ItemList load={getRoles} showSearch={true}>
        {#snippet item(role)}
            <RoleRow {role} {loadUsers} {loadTargets} />
        {/snippet}
        {#snippet empty()}
            <EmptyState
                title="No roles yet"
                hint="Roles connect users to the targets they may access"
            />
        {/snippet}
    </ItemList>
</ListSurface>
