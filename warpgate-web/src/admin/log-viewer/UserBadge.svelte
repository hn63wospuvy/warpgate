<script lang="ts">
    import { UserRound } from '@lucide/svelte'
    import { adminPermissions } from 'admin/lib/store'
    import EntityChip from './EntityChip.svelte'

    interface Props {
        id: string | undefined
        name: string
    }

    let { id, name }: Props = $props()
</script>

<EntityChip
    icon={UserRound}
    tone="user"
    {name}
    href={$adminPermissions.usersEdit && id
        ? `#/config/users/${id}`
        : undefined}
/>
