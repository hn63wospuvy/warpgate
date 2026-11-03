<script lang="ts">
    import { ChevronRight, Inbox, ShieldOff } from '@lucide/svelte'
    import { initials } from 'common/shell/session'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { serverInfo } from 'gateway/lib/store'
    import { tick } from 'svelte'
    import ApiTokenManager from './ApiTokenManager.svelte'
    import CredentialManager from './CredentialManager.svelte'
    import Panel from './profile/Panel.svelte'
    import PanelRow from './profile/PanelRow.svelte'

    interface Props {
        /** Section to bring into view, for the old sub-page URLs */
        focus?: 'credentials' | 'api-tokens'
    }

    const { focus }: Props = $props()

    const username = $derived($serverInfo?.username ?? '')
    const isAdmin = $derived(
        !!$serverInfo?.adminPermissions &&
            Object.values($serverInfo.adminPermissions).some(Boolean),
    )

    $effect(() => {
        if (!focus) {
            return
        }
        const id = focus === 'api-tokens' ? 'api-tokens' : 'sign-in'
        // Sections render after their data loads, so wait for them to appear
        let attempts = 0
        const timer = setInterval(async () => {
            await tick()
            const el = document.getElementById(id)
            if (el || ++attempts > 40) {
                clearInterval(timer)
                el?.scrollIntoView({ block: 'start' })
            }
        }, 50)
        return () => clearInterval(timer)
    })
</script>

<PageHeader
    title="Profile & security"
    subtitle="Manage how you sign in to Warpgate."
/>

<div class="profile">
    {#if $serverInfo}
        <section class="identity">
            <div class="avatar" aria-hidden="true">{initials(username)}</div>
            <div class="who">
                <div class="name">{username}</div>
                {#if $serverInfo.email}
                    <div class="sub">{$serverInfo.email}</div>
                {/if}
                {#if $serverInfo.authorizedViaTicket}
                    <div class="sub">signed in with a ticket</div>
                {:else if $serverInfo.authorizedViaSsoWithSingleLogout}
                    <div class="sub">signed in with single sign-on</div>
                {/if}
            </div>
            <div class="tags">
                <span class="tag">{isAdmin ? 'admin' : 'user'}</span>
                {#if $serverInfo.authorizedViaTicket}
                    <span class="tag">ticket</span>
                {/if}
            </div>
        </section>

        {#if $serverInfo.ownCredentialManagementAllowed}
            <CredentialManager />
        {:else}
            <Panel id="sign-in">
                <PanelRow
                    header
                    icon={ShieldOff}
                    title="Credentials"
                    subtitle="Credential management is disabled by your administrator."
                />
            </Panel>
        {/if}

        <ApiTokenManager />

        {#if $serverInfo.ticketSelfServiceEnabled}
            <Panel>
                <a class="link-row" href="#/ticket-requests">
                    <PanelRow
                        header
                        icon={Inbox}
                        title="Access requests"
                        subtitle="Request and manage self-service access tickets."
                    >
                        {#snippet actions()}
                            <ChevronRight size={18} />
                        {/snippet}
                    </PanelRow>
                </a>
            </Panel>
        {/if}
    {/if}
</div>

<style lang="scss">
    .profile {
        display: flex;
        flex-direction: column;
        gap: 16px;
        max-width: 780px;
        width: 100%;
    }

    .identity {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius-lg);
        padding: 20px;
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 16px;
    }

    .avatar {
        width: 56px;
        height: 56px;
        border-radius: 99px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
        display: grid;
        place-items: center;
        font: 600 20px var(--wg-sans);
        flex: none;
    }

    .who {
        flex: 1 1 200px;
        min-width: 0;
    }

    .name {
        font: 600 18px var(--wg-sans);
        overflow-wrap: anywhere;
    }

    .sub {
        font: 400 13px var(--wg-mono);
        color: var(--wg-muted);
    }

    .tags {
        display: flex;
        gap: 6px;
    }

    .tag {
        font: 500 12px var(--wg-mono);
        padding: 3px 8px;
        border-radius: 6px;
        background: var(--wg-surface2);
    }

    .link-row {
        display: block;
        color: inherit;
        text-decoration: none !important;

        &:hover {
            background: var(--wg-surface2);
        }

        :global(svg) {
            color: var(--wg-muted);
        }
    }
</style>
