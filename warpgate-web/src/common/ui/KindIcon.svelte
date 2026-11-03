<script lang="ts">
    import type { TargetKind } from 'gateway/lib/api'
    import { kindIcon, kindTint } from './kinds'

    interface Props {
        kind: TargetKind
        size?: number
    }

    const { kind, size = 38 }: Props = $props()
    const Icon = $derived(kindIcon(kind))
</script>

<div
    class="kind-icon"
    style="{kindTint(kind)} width: {size}px; height: {size}px;"
    aria-hidden="true"
>
    <Icon size={Math.round(size * 0.47)} />
</div>

<style>
    .kind-icon {
        border-radius: 10px;
        display: grid;
        place-items: center;
        flex: none;
    }
</style>
