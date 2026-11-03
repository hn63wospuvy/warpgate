<script lang="ts">
    import type { TargetKind } from 'gateway/lib/api'
    import { kindLabel, kindTint } from './kinds'

    interface Props {
        kind: TargetKind
        class?: string
    }

    const { kind, class: className = '' }: Props = $props()
</script>

<span class="kind-badge {className}" style={kindTint(kind)}
    >{kindLabel(kind)}</span
>

<style>
    .kind-badge {
        font: 600 11px var(--wg-mono);
        padding: 3px 8px;
        border-radius: 6px;
        flex: none;
        white-space: nowrap;
    }
</style>
