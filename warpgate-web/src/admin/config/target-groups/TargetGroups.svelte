<script lang="ts">
    import { ArrowLeft, ChevronRight, Plus } from '@lucide/svelte'
    import ListSurface from 'admin/config/ui/ListSurface.svelte'
    import { api, type TargetGroup } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import EmptyState from 'common/EmptyState.svelte'
    import GroupColorIcon from 'common/GroupColorIcon.svelte'
    import ItemList, {
        type LoadOptions,
        type PaginatedResponse,
    } from 'common/ItemList.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { compare as naturalCompareFactory } from 'natural-orderby'
    import { from, map, type Observable } from 'rxjs'
    import { link } from 'svelte-spa-router'

    function getTargetGroups(
        options: LoadOptions,
    ): Observable<PaginatedResponse<TargetGroup>> {
        // The API has no search parameter, so the search box filters here.
        const search = options.search?.toLowerCase()
        return from(api.listTargetGroups()).pipe(
            map(groups => {
                const matching = search
                    ? groups.filter(g => g.name.toLowerCase().includes(search))
                    : groups
                const sorted = matching.sort((a, b) =>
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

<PageHeader
    title="Target groups"
    subtitle="Organize targets into groups for the target list."
>
    {#snippet back()}
        <a href="/config/targets" use:link>
            <ArrowLeft size={16} />
            Target configuration
        </a>
    {/snippet}
    {#snippet actions()}
        <a
            class="btn btn-primary"
            href="/config/target-groups/create"
            class:disabled={!$adminPermissions.targetsCreate}
            use:link
        >
            <Plus size={16} />
            Add group
        </a>
    {/snippet}
</PageHeader>

<ListSurface>
    <ItemList load={getTargetGroups} showSearch={true}>
        {#snippet empty()}
            <EmptyState
                title="No target groups yet"
                hint="Target groups help organize your targets for easier management"
            />
        {/snippet}
        {#snippet item(group)}
            <a
                class="list-group-item list-group-item-action"
                href="/config/target-groups/{group.id}"
                use:link
            >
                <div class="row-lead">
                    <div class="row-tile">
                        <GroupColorIcon color={group.color ?? ''} />
                    </div>
                    <div class="row-text">
                        <div class="row-title">{group.name}</div>
                        {#if group.description}
                            <div class="row-desc">{group.description}</div>
                        {/if}
                    </div>
                </div>
                <div class="row-end">
                    <ChevronRight size={16} />
                </div>
            </a>
        {/snippet}
    </ItemList>
</ListSurface>
