<script lang="ts">
    import { ChevronRight, Shield } from '@lucide/svelte'
    import type { Role, Target, User } from 'admin/lib/api'
    import { link } from 'svelte-spa-router'
    import StatusPill from './ui/StatusPill.svelte'
    import Tag from './ui/Tag.svelte'

    interface Props {
        role: Role
        loadUsers: (id: string) => Promise<User[] | undefined>
        loadTargets: (id: string) => Promise<Target[] | undefined>
    }

    const { role, loadUsers, loadTargets }: Props = $props()

    const MAX_TARGETS = 6

    let members = $state<number>()
    let targets = $state<Target[]>()

    $effect(() => {
        const id = role.id
        loadUsers(id).then(u => {
            if (id === role.id) {
                members = u?.length
            }
        })
        loadTargets(id).then(t => {
            if (id === role.id) {
                targets = t
            }
        })
    })
</script>

<a
    class="list-group-item list-group-item-action"
    href="/config/access-roles/{role.id}"
    use:link
>
    <div class="row-lead">
        <div class="row-tile accent"><Shield size={17} /></div>
        <div class="row-text">
            <div class="row-title mono">{role.name}</div>
            {#if role.description}
                <div class="row-desc">{role.description}</div>
            {/if}
        </div>
    </div>
    <div class="row-chips">
        {#each (targets ?? []).slice(0, MAX_TARGETS) as target (target.id)}
            <Tag outlined={false}>{target.name}</Tag>
        {/each}
        {#if targets && targets.length > MAX_TARGETS}
            <Tag outlined={false}>+{targets.length - MAX_TARGETS}</Tag>
        {/if}
    </div>
    {#if role.isDefault}
        <StatusPill tone="accent" title="Assigned to all new users">
            Default
        </StatusPill>
    {/if}
    <div class="row-end">
        {#if members !== undefined}
            <span class="members">
                {members}
                {members === 1 ? 'member' : 'members'}
            </span>
        {/if}
        <ChevronRight size={16} />
    </div>
</a>

<style>
    .accent {
        background: var(--wg-accent-soft) !important;
        color: var(--wg-accent-strong) !important;
    }

    .members {
        font-size: 12px;
        white-space: nowrap;
    }
</style>
