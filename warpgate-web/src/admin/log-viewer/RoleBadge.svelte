<script lang="ts">
    import { ShieldCheck, UsersRound } from '@lucide/svelte'
    import EntityChip from './EntityChip.svelte'

    interface Props {
        id: string
        name: string
        type?: 'access' | 'admin'
    }

    let { id, name, type = 'access' }: Props = $props()

    const path = $derived(type === 'admin' ? 'admin-roles' : 'access-roles')
</script>

<EntityChip
    icon={type === 'admin' ? ShieldCheck : UsersRound}
    tone={type}
    {name}
    href="#/config/{path}/{id}"
/>
