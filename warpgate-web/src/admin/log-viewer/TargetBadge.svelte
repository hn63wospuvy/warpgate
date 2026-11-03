<script lang="ts">
    import { Server } from '@lucide/svelte'
    import { adminPermissions } from 'admin/lib/store'
    import EntityChip from './EntityChip.svelte'

    interface Props {
        id: string | undefined
        name: string
    }

    let { id, name }: Props = $props()
</script>

<EntityChip
    icon={Server}
    tone="target"
    {name}
    href={$adminPermissions.targetsEdit && id
        ? `#/config/targets/${id}`
        : undefined}
/>
