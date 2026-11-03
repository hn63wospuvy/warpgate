<script lang="ts">
    import { ChevronRight } from '@lucide/svelte'
    import type { Role, Target } from 'admin/lib/api'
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

    function address(t: Target): string {
        const o = t.options
        switch (o.kind) {
            case 'Ssh':
            case 'MySql':
            case 'Postgres':
            case 'Rdp':
            case 'Vnc':
                return o.host ? `${o.host}:${o.port}` : ''
            case 'Http':
                return o.url
            case 'Kubernetes':
                return o.clusterUrl
            default:
                return ''
        }
    }

    const hostPort = $derived(address(target))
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
