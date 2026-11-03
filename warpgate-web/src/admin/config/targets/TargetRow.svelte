<script lang="ts">
    import { ChevronRight, Lock } from '@lucide/svelte'
    import type { Role, Target } from 'admin/lib/api'
    import { targetAddress } from 'admin/lib/targetAddress'
    import KindBadge from 'common/ui/KindBadge.svelte'
    import KindIcon from 'common/ui/KindIcon.svelte'
    import { link } from 'svelte-spa-router'
    import Tag from '../ui/Tag.svelte'

    interface Props {
        target: Target
        loadRoles: (id: string) => Promise<Role[]>
    }

    const { target, loadRoles }: Props = $props()

    const MAX_ROLES = 4

    let roles = $state<Role[]>()

    $effect(() => {
        const id = target.id
        loadRoles(id).then(r => {
            if (id === target.id) {
                roles = r
            }
        })
    })

    const hostPort = $derived(targetAddress(target.options))
</script>

<a
    class="list-group-item list-group-item-action"
    href="/config/targets/{target.id}"
    use:link
>
    <div class="row-lead">
        <KindIcon kind={target.options.kind} />
        <div class="row-text">
            <div class="row-title mono">{target.name}</div>
            {#if hostPort}
                <div class="row-sub">{hostPort}</div>
            {:else if target.description}
                <div class="row-desc">{target.description}</div>
            {/if}
        </div>
    </div>
    <KindBadge kind={target.options.kind} />
    <div class="tail">
        {#if target.requireApproval}
            <span class="approval" title="Requires admin approval">
                <Lock size={14} aria-label="Requires admin approval" />
            </span>
        {/if}
        <div class="row-chips">
            {#each (roles ?? []).slice(0, MAX_ROLES) as role (role.id)}
                <Tag>{role.name}</Tag>
            {/each}
            {#if roles && roles.length > MAX_ROLES}
                <Tag>+{roles.length - MAX_ROLES}</Tag>
            {/if}
        </div>
        <span class="chevron"><ChevronRight size={16} /></span>
    </div>
</a>

<style>
    .approval {
        display: inline-flex;
        color: var(--wg-warn);
    }

    .tail {
        display: flex;
        align-items: center;
        gap: 12px;
        flex: 1 1 180px;
        min-width: 0;
    }

    .chevron {
        display: grid;
        place-items: center;
        color: var(--wg-muted);
        flex: none;
        margin-left: auto;
    }
</style>
