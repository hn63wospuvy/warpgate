<script lang="ts">
    import RoleBadge from './RoleBadge.svelte'

    interface Props {
        id: string
        name: string
    }

    let { id, name }: Props = $props()
</script>

<RoleBadge {id} {name} type="access" />
