<script lang="ts">
    import { ArrowLeft, ShieldCheck } from '@lucide/svelte'
    import { logout, singleLogout } from 'common/shell/session'
    import { reloadServerInfo, serverInfo } from 'gateway/lib/store'
    import AuthLayout from 'gateway/profile/AuthLayout.svelte'
    import OtpEnrollment from 'gateway/profile/OtpEnrollment.svelte'
    import { push } from 'svelte-spa-router'
    import { api } from './lib/api'

    async function createOtp(secretKey: number[]) {
        await api.addMyOtp({
            newOtpCredential: {
                secretKey,
            },
        })
        await reloadServerInfo()
        push('/')
    }
</script>

<AuthLayout wide>
    <div class="auth-icon"><ShieldCheck size={22} /></div>
    <div class="auth-title">
        <h1>Set up two-factor authentication</h1>
        <p>
            Before you can use Warpgate, add a second factor to protect
            {#if $serverInfo?.username}
                <strong>{$serverInfo.username}</strong>.
            {:else}
                your account.
            {/if}
        </p>
    </div>

    {#if $serverInfo?.username}
        <OtpEnrollment
            username={$serverInfo.username}
            confirm={createOtp}
            confirmLabel="Confirm and continue"
        />
    {/if}

    <button
        type="button"
        class="auth-link"
        onclick={$serverInfo?.localLogoutDisabled ? singleLogout : logout}
    >
        <ArrowLeft size={14} />
        Sign out
    </button>
</AuthLayout>

<style lang="scss">
    strong {
        color: var(--wg-text);
        font-weight: 600;
    }
</style>
