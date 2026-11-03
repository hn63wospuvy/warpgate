<script lang="ts">
    import {
        ArrowLeft,
        ChevronRight,
        ScrollText,
        TriangleAlert,
    } from '@lucide/svelte'
    import { Alert, FormGroup, Input, Tooltip } from '@sveltestrap/sveltestrap'
    import { type AdminRole, api, type User } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import ItemList, { type PaginatedResponse } from 'common/ItemList.svelte'
    import Loadable from 'common/Loadable.svelte'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import Avatar from './ui/Avatar.svelte'
    import ListSurface from './ui/ListSurface.svelte'
    import * as rx from 'rxjs'
    import { link, replace } from 'svelte-spa-router'
    import {
        ADMIN_PERMISSIONS,
        type AdminPermissionDef,
        type AdminRolePermissionKey,
        adminPermissions,
    } from '../lib/store'

    interface Props {
        params: { id: string }
    }

    let { params }: Props = $props()

    let error: string | null = $state(null)
    let role: AdminRole | undefined = $state()
    const initPromise = init()

    let disabled = $state(false)

    async function init() {
        role = await api.getAdminRole({ id: params.id })
        disabled =
            role.name === 'warpgate:admin' ||
            !$adminPermissions.adminRolesManage
        return role
    }

    function loadUsers(): rx.Observable<PaginatedResponse<User>> {
        return rx.from(api.getAdminRoleUsers({ id: params.id })).pipe(
            rx.map(users => ({
                items: users,
                offset: 0,
                total: users.length,
            })),
        )
    }

    // build grouped permission list by category for rendering
    interface PermGroup {
        category: string
        perms: AdminPermissionDef[]
    }
    const permGroups: PermGroup[] = []

    const map: Record<string, AdminPermissionDef[]> = {}
    for (const p of ADMIN_PERMISSIONS) {
        const cat = p.category ?? 'Other'
        map[cat] ??= []
        map[cat].push(p)
    }
    for (const [cat, perms] of Object.entries(map)) {
        permGroups.push({ category: cat, perms })
    }

    // recursively enables a permission and all of its parent dependencies
    function enablePermissionDependenciesRecursive(
        obj: AdminRole,
        key: AdminRolePermissionKey,
    ) {
        obj[key] = true
        const def = ADMIN_PERMISSIONS.find(p => p.key === key)
        if (def?.deps) {
            for (const parent of def.deps) {
                enablePermissionDependenciesRecursive(obj, parent)
            }
        }
    }

    // recursively disables a permission and any children that depend on it
    function disablePermissionDependantsRecursive(
        obj: AdminRole,
        key: AdminRolePermissionKey,
    ) {
        obj[key] = false
        // find all permissions that list this key as a dependency
        for (const p of ADMIN_PERMISSIONS) {
            if (p.deps?.includes(key)) {
                disablePermissionDependantsRecursive(obj, p.key)
            }
        }
    }

    // fallback normalization used on save to guarantee consistency
    function normalizePermissions(obj: AdminRole) {
        // build dependency map from definitions (child -> parents)
        const deps = new Map<AdminRolePermissionKey, AdminRolePermissionKey[]>()
        for (const p of ADMIN_PERMISSIONS) {
            if (p.deps) {
                deps.set(p.key, p.deps)
            }
        }
        let changed = true
        while (changed) {
            changed = false
            for (const [child, parents] of deps.entries()) {
                // if child is granted, ensure all parents granted
                if (obj[child]) {
                    for (const parent of parents) {
                        if (!obj[parent]) {
                            obj[parent] = true
                            changed = true
                        }
                    }
                }
                // if any parent is revoked, child must be revoked as well
                if (obj[child] && parents.some(p => !obj[p])) {
                    obj[child] = false
                    changed = true
                }
            }
        }
    }

    async function update() {
        if (!role) return
        try {
            normalizePermissions(role)
            role = await api.updateAdminRole({
                id: params.id,
                adminRoleDataRequest: role,
            })
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    async function remove() {
        if (!role) return
        if (confirm(`Delete admin role ${role.name}?`)) {
            await api.deleteAdminRole(role)
            replace('/config/admin-roles')
        }
    }
</script>

<div class="role-page">
    <Loadable promise={initPromise} bind:value={role}>
        {#snippet children(role)}
            <PageHeader
                title={role.name}
                subtitle="Admin role. Members get these permissions in the admin interface."
            >
                {#snippet back()}
                    <a href="/config/admin-roles" use:link>
                        <ArrowLeft size={16} />
                        Admin roles
                    </a>
                {/snippet}
            </PageHeader>

            <Section id="general" title="General">
                <div class="field-grid">
                    <FormGroup floating label="Name">
                        <Input
                            class="mono-input"
                            bind:value={role.name}
                            {disabled}
                        />
                    </FormGroup>

                    <FormGroup floating label="Description">
                        <Input bind:value={role.description} {disabled} />
                    </FormGroup>
                </div>
            </Section>

            <Section
                id="permissions"
                title="Permissions"
                description="Granting a permission also grants the ones it depends on."
            >
                <div class="perm-grid">
                    {#each permGroups as { category, perms } (category)}
                        <div class="perm-group">
                            <div class="wg-section-label">{category}</div>
                            {#each perms as { key, label } (key)}
                                <label class="form-check perm">
                                    <input
                                        class="form-check-input"
                                        type="checkbox"
                                        bind:checked={role[key]}
                                        {disabled}
                                        onchange={e => {
                                            const checked = (
                                                e.target as HTMLInputElement
                                            ).checked
                                            if (checked) {
                                                enablePermissionDependenciesRecursive(
                                                    role,
                                                    key,
                                                )
                                            } else {
                                                disablePermissionDependantsRecursive(
                                                    role,
                                                    key,
                                                )
                                            }
                                        }}
                                    >
                                    <span class="form-check-label">
                                        {label}
                                        {#if ADMIN_PERMISSIONS.find(
                                            p => p.key === key,
                                        )?.dangerous}
                                            <span
                                                id="warn-{key}"
                                                class="danger-mark"
                                            >
                                                <TriangleAlert size={14} />
                                            </span>
                                            <Tooltip
                                                target="warn-{key}"
                                                animation
                                                delay="250"
                                            >
                                                Grants the ability to manage
                                                admin roles; use with care.
                                            </Tooltip>
                                        {/if}
                                    </span>
                                </label>
                            {/each}
                        </div>
                    {/each}
                </div>
            </Section>

            {#if error}
                <Alert color="danger">{error}</Alert>
            {/if}

            <StickyActionBar>
                {#snippet start()}
                    <a
                        href="/log/admin-role/{params.id}"
                        use:link
                        class="btn btn-secondary"
                    >
                        <ScrollText size={16} />
                        Audit log
                    </a>
                {/snippet}

                <AsyncButton {disabled} color="danger" click={remove}>
                    Delete role
                </AsyncButton>

                <AsyncButton color="primary" {disabled} click={update}>
                    Save changes
                </AsyncButton>
            </StickyActionBar>

            <Section id="users" title="Members" plain>
                <ListSurface>
                    <ItemList load={loadUsers}>
                        {#snippet item(user)}
                            <a
                                class="list-group-item list-group-item-action"
                                href="/config/users/{user.id}"
                                use:link
                            >
                                <div class="row-lead">
                                    <Avatar name={user.username} />
                                    <div class="row-text">
                                        <div class="row-title">
                                            {user.username}
                                        </div>
                                        {#if user.description}
                                            <div class="row-desc">
                                                {user.description}
                                            </div>
                                        {/if}
                                    </div>
                                </div>
                                <div class="row-end">
                                    <ChevronRight size={16} />
                                </div>
                            </a>
                        {/snippet}
                        {#snippet empty()}
                            <EmptyState
                                title="No members"
                                hint="Assign this admin role from a user's page"
                            />
                        {/snippet}
                    </ItemList>
                </ListSurface>
            </Section>
        {/snippet}
    </Loadable>
</div>

<style lang="scss">
    .role-page {
        max-width: 780px;
        width: 100%;
        display: flex;
        flex-direction: column;
    }

    .field-grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
        gap: 0 14px;
    }

    .perm-grid {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
        gap: 18px 24px;
    }

    .perm-group {
        display: flex;
        flex-direction: column;
        gap: 6px;
    }

    .perm {
        margin: 0;
        font-size: 14px;
        cursor: pointer;
    }

    .danger-mark {
        display: inline-flex;
        vertical-align: -2px;
        margin-left: 4px;
        color: var(--wg-warn);
    }

    .role-page :global(.sectioned-form-section.plain) {
        margin-top: 12px;
        gap: 10px;
    }
</style>
