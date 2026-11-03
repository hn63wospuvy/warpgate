<script lang="ts">
    import { Check } from '@lucide/svelte'
    import { toastMessage } from './toast'
</script>

{#if $toastMessage}
    <div class="toast-pill" role="status">
        <Check size={16} />{$toastMessage}
    </div>
{/if}

<style>
    .toast-pill {
        position: fixed;
        left: 50%;
        bottom: calc(24px + env(safe-area-inset-bottom, 0px));
        transform: translateX(-50%);
        z-index: 2000;
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 16px;
        border-radius: 99px;
        background: var(--wg-text);
        color: var(--wg-bg);
        font: 500 14px var(--wg-sans);
        box-shadow: var(--wg-shadow);
        max-width: calc(100vw - 32px);
    }
</style>
