<script lang="ts">
    import { Tooltip } from '@sveltestrap/sveltestrap'
    import type { AdminRole } from 'admin/lib/api'
    import { uuid } from 'common/helpers'
    import { ADMIN_PERMISSIONS } from '../lib/store'

    interface Props {
        role: AdminRole
    }

    const { role }: Props = $props()

    // Unique per instance: the same role's badge can appear more than once
    const id = `admin-role-perms-${uuid()}`

    const count = $derived(
        ADMIN_PERMISSIONS.reduce((n, p) => n + (role[p.key] ? 1 : 0), 0),
    )

    const lists = $derived.by(() => {
        const categories = [
            ...new Set(
                ADMIN_PERMISSIONS.filter(p => role[p.key]).map(p => p.category),
            ),
        ]
        return categories
            .map(cat => {
                const perms = ADMIN_PERMISSIONS.filter(
                    p => p.category === cat && role[p.key],
                ).map(p => p.label)
                if (!perms.length) {
                    return null
                }
                return [cat, perms.join(', ')] as [string, string]
            })
            .filter((x): x is [string, string] => !!x)
    })
</script>

<span class="perm-count" {id}>
    {count}
    {count === 1 ? 'permission' : 'permissions'}
</span>
<Tooltip target={id} delay="250">
    <div class="text-start">
        {#each lists as [category, perms] (category)}
            <div>{category}: <span class="opacity-75">{perms}</span></div>
        {/each}
    </div>
</Tooltip>

<style>
    .perm-count {
        font: 500 12px var(--wg-mono);
        padding: 3px 8px;
        border-radius: 6px;
        background: var(--wg-surface2);
        color: var(--wg-muted);
        white-space: nowrap;
    }
</style>
