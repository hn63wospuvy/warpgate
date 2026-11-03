<script lang="ts">
    import { ArrowLeft, ChevronRight, ScrollText } from '@lucide/svelte'
    import { Alert, FormGroup, Input } from '@sveltestrap/sveltestrap'
    import { api, type Role, type Target, type User } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import ItemList, { type PaginatedResponse } from 'common/ItemList.svelte'
    import Loadable from 'common/Loadable.svelte'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import KindIcon from 'common/ui/KindIcon.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import * as rx from 'rxjs'
    import { link, replace } from 'svelte-spa-router'
    import { adminPermissions } from '../lib/store'
    import Avatar from './ui/Avatar.svelte'
    import ListSurface from './ui/ListSurface.svelte'

    interface Props {
        params: { id: string }
    }

    let { params }: Props = $props()

    let error: string | null = $state(null)
    let role: Role | undefined = $state()
    const initPromise = init()

    async function init() {
        role = await api.getRole({ id: params.id })
        return role
    }

    function loadUsers(): rx.Observable<PaginatedResponse<User>> {
        return rx
            .from(
                api.getRoleUsers({
                    id: params.id,
                }),
            )
            .pipe(
                rx.map(targets => ({
                    items: targets,
                    offset: 0,
                    total: targets.length,
                })),
            )
    }

    function loadTargets(): rx.Observable<PaginatedResponse<Target>> {
        return rx
            .from(
                api.getRoleTargets({
                    id: params.id,
                }),
            )
            .pipe(
                rx.map(targets => ({
                    items: targets,
                    offset: 0,
                    total: targets.length,
                })),
            )
    }

    async function update() {
        if (!role) return
        try {
            role = await api.updateRole({
                id: params.id,
                roleDataRequest: role,
            })
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    async function remove() {
        if (!role) return
        if (confirm(`Delete role ${role.name}?`)) {
            await api.deleteRole(role)
            replace('/config/access-roles')
        }
    }
</script>

<div class="role-page">
    <Loadable promise={initPromise} bind:value={role}>
        {#snippet children(role)}
            <PageHeader
                title={role.name}
                subtitle="Access role. Users with this role can reach its targets."
            >
                {#snippet back()}
                    <a href="/config/access-roles" use:link>
                        <ArrowLeft size={16} />
                        Roles
                    </a>
                {/snippet}
            </PageHeader>

            <Section id="general" title="General">
                <div class="field-grid">
                    <FormGroup floating label="Name">
                        <Input
                            class="mono-input"
                            bind:value={role.name}
                            disabled={!$adminPermissions.accessRolesEdit}
                        />
                    </FormGroup>

                    <FormGroup floating label="Description">
                        <Input
                            bind:value={role.description}
                            disabled={!$adminPermissions.accessRolesEdit}
                        />
                    </FormGroup>
                </div>

                <label class="switch-row" for="isDefault">
                    <Input
                        id="isDefault"
                        type="switch"
                        bind:checked={role.isDefault}
                        disabled={!$adminPermissions.accessRolesEdit}
                    />
                    <span>Automatically assign to all new users</span>
                </label>
            </Section>

            {#if error}
                <Alert color="danger">{error}</Alert>
            {/if}

            <StickyActionBar>
                {#snippet start()}
                    <a
                        href="/log/access-role/{params.id}"
                        use:link
                        class="btn btn-secondary"
                    >
                        <ScrollText size={16} />
                        Audit log
                    </a>
                {/snippet}

                <AsyncButton
                    disabled={!$adminPermissions.accessRolesDelete}
                    color="danger"
                    click={remove}
                >
                    Delete role
                </AsyncButton>

                <AsyncButton
                    color="primary"
                    disabled={!$adminPermissions.accessRolesEdit}
                    click={update}
                >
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
                                hint="Assign this role from a user's page"
                            />
                        {/snippet}
                    </ItemList>
                </ListSurface>
            </Section>

            <Section id="targets" title="Targets" plain>
                <ListSurface>
                    <ItemList load={loadTargets}>
                        {#snippet item(target)}
                            <a
                                class="list-group-item list-group-item-action"
                                href="/config/targets/{target.id}"
                                use:link
                            >
                                <div class="row-lead">
                                    <KindIcon kind={target.options.kind} />
                                    <div class="row-text">
                                        <div class="row-title mono">
                                            {target.name}
                                        </div>
                                        {#if target.description}
                                            <div class="row-desc">
                                                {target.description}
                                            </div>
                                        {/if}
                                    </div>
                                </div>
                                <div class="row-end">
                                    <KindBadge kind={target.options.kind} />
                                    <ChevronRight size={16} />
                                </div>
                            </a>
                        {/snippet}
                        {#snippet empty()}
                            <EmptyState
                                title="No targets"
                                hint="Allow this role on a target's page"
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

    .switch-row {
        display: flex;
        align-items: center;
        gap: 10px;
        font-size: 14px;
        cursor: pointer;

        :global(.form-check) {
            margin: 0;
        }
    }

    // Section headings of the plain list sections
    .role-page :global(.sectioned-form-section.plain) {
        margin-top: 12px;
        gap: 10px;
    }
</style>
