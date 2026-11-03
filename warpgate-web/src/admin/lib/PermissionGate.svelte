<script lang="ts">
    import { Lock } from '@lucide/svelte'
    import type { Snippet } from 'svelte'
    import { type AdminPermissionKey, adminPermissions } from './store'

    /**
     * Render children only if the given admin permission is granted.
     * If not, `message` is shown instead (defaults to nothing).
     */
    interface Props {
        perm: AdminPermissionKey
        message?: string
        children?: Snippet
    }

    const { perm, message, children }: Props = $props()
</script>

{#if $adminPermissions[perm]}
    {@render children?.()}
{:else if message}
    <div class="permission-gate" role="status">
        <Lock size={16} />
        <span>{message}</span>
    </div>
{/if}

<style>
    .permission-gate {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 14px 16px;
        border-radius: var(--wg-radius-lg);
        border: 1px dashed var(--wg-line-strong);
        color: var(--wg-muted);
        font-size: 14px;
    }
</style>
