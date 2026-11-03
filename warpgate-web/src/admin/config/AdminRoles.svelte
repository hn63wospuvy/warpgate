<script lang="ts">
    import { ChevronRight, ShieldUser } from '@lucide/svelte'
    import { type AdminRole, api } from 'admin/lib/api'
    import PermissionGate from 'admin/lib/PermissionGate.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import ItemList, {
        type LoadOptions,
        type PaginatedResponse,
    } from 'common/ItemList.svelte'
    import * as rx from 'rxjs'
    import { link } from 'svelte-spa-router'
    import { adminPermissions } from '../lib/store'
    import AdminRolePermissionsBadge from './AdminRolePermissionsBadge.svelte'
    import ListSurface from './ui/ListSurface.svelte'

    function loadRoles(
        options: LoadOptions,
    ): rx.Observable<PaginatedResponse<AdminRole>> {
        if (!$adminPermissions.adminRolesManage) {
            return rx.from([])
        }
        return rx.from(api.getAdminRoles({ search: options.search })).pipe(
            rx.map(targets => ({
                items: targets,
                offset: 0,
                total: targets.length,
            })),
        )
    }
</script>

<PermissionGate
    perm="adminRolesManage"
    message="You have no permission to manage admin roles."
>
    <ListSurface>
        <ItemList load={loadRoles} showSearch={true}>
            {#snippet item(role)}
                <a
                    class="list-group-item list-group-item-action"
                    href="/config/admin-roles/{role.id}"
                    use:link
                >
                    <div class="row-lead">
                        <div class="row-tile"><ShieldUser size={17} /></div>
                        <div class="row-text">
                            <div class="row-title mono">{role.name}</div>
                            {#if role.description}
                                <div class="row-desc">{role.description}</div>
                            {/if}
                        </div>
                    </div>
                    <div class="row-end">
                        <AdminRolePermissionsBadge {role} />
                        <ChevronRight size={16} />
                    </div>
                </a>
            {/snippet}
            {#snippet empty()}
                <EmptyState
                    title="No admin roles defined"
                    hint="Admin roles grant users access to parts of this admin UI"
                />
            {/snippet}
        </ItemList>
    </ListSurface>
</PermissionGate>
