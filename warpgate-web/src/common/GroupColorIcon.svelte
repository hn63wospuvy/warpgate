<script lang="ts">
    import { ChevronRight } from '@lucide/svelte'
    import type { BootstrapThemeColor } from 'gateway/lib/api'

    const {
        color,
        collapsed = false,
    }: {
        color: BootstrapThemeColor | ''
        collapsed?: boolean
    } = $props()
</script>

<span
    class="group-color-icon text-{(color || 'secondary').toLowerCase()}"
    aria-hidden="true"
>
    {#if collapsed}
        <ChevronRight size={14} />
    {:else}
        <span class="dot"></span>
    {/if}
</span>

<style>
    .group-color-icon {
        display: inline-grid;
        place-items: center;
        width: 16px;
        height: 16px;
        flex: none;
    }

    .dot {
        width: 10px;
        height: 10px;
        border-radius: 99px;
        background: currentColor;
    }
</style>
