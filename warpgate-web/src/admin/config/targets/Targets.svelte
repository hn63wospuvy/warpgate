<script lang="ts">
    import { ChevronDown, FolderTree, Plus } from '@lucide/svelte'
    import {
        Alert,
        Dropdown,
        DropdownItem,
        DropdownMenu,
        DropdownToggle,
    } from '@sveltestrap/sveltestrap'
    import {
        api,
        type Role,
        type Target,
        type TargetGroup,
    } from 'admin/lib/api'
    import { autosave } from 'common/autosave'
    import CollapsibleGroupHeader from 'common/CollapsibleGroupHeader.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import GroupColorIcon from 'common/GroupColorIcon.svelte'
    import { orderForGroupedList, resolveGroup } from 'common/groups'
    import ItemList, {
        type LoadOptions,
        type PaginatedResponse,
    } from 'common/ItemList.svelte'
    import ListOverflowMenu from 'common/ListOverflowMenu.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { compare as naturalCompareFactory } from 'natural-orderby'
    import { from, map, type Observable } from 'rxjs'
    import { link } from 'svelte-spa-router'
    import { adminPermissions } from '../../lib/store'
    import ListSurface from '../ui/ListSurface.svelte'
    import { memoAsync } from '../ui/memo'
    import TargetRow from './TargetRow.svelte'

    let error: string | undefined = $state()
    let groups: TargetGroup[] = $state([])
    let selectedGroup: TargetGroup | undefined = $state()

    // Role chips of each visible row, fetched lazily and cached
    const loadRoles = memoAsync<string, Role[]>(
        id => api.getTargetRoles({ id }),
        [],
    )

    const [collapsedGroups] = autosave<string[]>(
        'admin-target-list:collapsed-groups',
        [],
    )

    const groupsPromise = api
        .listTargetGroups()
        .then(result => {
            const natural = naturalCompareFactory()
            groups = result.sort((a, b) =>
                natural(a.name.toLowerCase(), b.name.toLowerCase()),
            )
        })
        .catch(async err => {
            error = await stringifyError(err)
            groups = []
        })

    function getTargets(
        options: LoadOptions,
    ): Observable<PaginatedResponse<Target>> {
        return from(
            Promise.all([
                groupsPromise,
                api.getTargets({
                    search: options.search,
                    groupId: selectedGroup?.id,
                }),
            ]),
        ).pipe(
            map(([_, targets]) =>
                orderForGroupedList(targets, options.search, {
                    groupId: t => t.groupId,
                    groupName: t =>
                        groups.find(g => g.id === t.groupId)?.name ?? '',
                    name: t => t.name,
                }),
            ),
            map(targets => ({
                items: targets,
                offset: 0,
                total: targets.length,
            })),
        )
    }

    function groupInfoFromTarget(target: Target) {
        return resolveGroup(groups.find(g => g.id === target.groupId))
    }
</script>

<div class="targets-page">
    <PageHeader
        title="Target configuration"
        subtitle="Servers, databases and web apps behind Warpgate."
    >
        {#snippet actions()}
            <a class="btn btn-secondary" href="/config/target-groups" use:link>
                <FolderTree size={16} />
                Target groups
            </a>
            <a
                class="btn btn-primary"
                href="/config/targets/create"
                class:disabled={!$adminPermissions.targetsCreate}
                use:link
            >
                <Plus size={16} />
                Add target
            </a>
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <ListSurface>
        {#key selectedGroup}
            <ItemList
                load={getTargets}
                showSearch={true}
                groupObject={groupInfoFromTarget}
                groupKey={group => group.id}
                virtual
                bind:collapsedGroups={$collapsedGroups}
            >
                {#snippet header(_items, groupControls)}
                    {#if groups.length > 0}
                        <Dropdown>
                            <DropdownToggle
                                color="secondary"
                                class="group-filter"
                            >
                                {#if selectedGroup?.color}
                                    <GroupColorIcon
                                        color={selectedGroup.color}
                                    />
                                {/if}
                                {selectedGroup?.name ?? 'All groups'}
                                <ChevronDown size={14} />
                            </DropdownToggle>
                            <DropdownMenu end>
                                <DropdownItem
                                    onclick={() => {
                                        selectedGroup = undefined
                                    }}
                                >
                                    All groups
                                </DropdownItem>
                                {#each groups as group (group.id)}
                                    <DropdownItem
                                        onclick={() => {
                                            selectedGroup = group
                                        }}
                                        class="d-flex align-items-center gap-2"
                                    >
                                        <GroupColorIcon
                                            color={group.color ?? ''}
                                        />
                                        {group.name}
                                    </DropdownItem>
                                {/each}
                            </DropdownMenu>
                        </Dropdown>
                    {/if}
                    <ListOverflowMenu {groupControls} />
                {/snippet}
                {#snippet empty()}
                    <EmptyState
                        title="No targets yet"
                        hint="Targets are destinations on the internal network that your users will connect to"
                    >
                        {#if $adminPermissions.targetsCreate}
                            <a
                                class="btn btn-primary"
                                href="/config/targets/create"
                                use:link
                            >
                                <Plus size={16} />
                                Add target
                            </a>
                        {/if}
                    </EmptyState>
                {/snippet}
                {#snippet groupHeader(group, state)}
                    <CollapsibleGroupHeader {group} {state} />
                {/snippet}
                {#snippet item(target)}
                    <TargetRow {target} {loadRoles} />
                {/snippet}
            </ItemList>
        {/key}
    </ListSurface>
</div>

<style>
    .targets-page {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }
</style>
