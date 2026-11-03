<script lang="ts">
    import { ArrowLeft, RefreshCw, Search, UserPlus } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import {
        api,
        type LdapServerResponse,
        type LdapUserResponse,
    } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import EmptyState from 'common/EmptyState.svelte'
    import { stringifyError } from 'common/errors'
    import Loadable from 'common/Loadable.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link } from 'svelte-spa-router'
    import Avatar from '../ui/Avatar.svelte'
    import ListSurface from '../ui/ListSurface.svelte'
    import StatusPill from '../ui/StatusPill.svelte'

    interface Props {
        params: { id: string }
    }

    let { params }: Props = $props()

    let server = $state<LdapServerResponse | null>(null)
    let users = $state<LdapUserResponse[]>([])
    let error = $state<string | null>(null)
    let success = $state<string | null>(null)
    let searchTerm = $state('')

    let selectedUserDns = $state<string[]>([])

    async function load() {
        server = await api.getLdapServer({ id: params.id })
        await loadUsers()
    }

    async function loadUsers() {
        error = null
        try {
            users = await api.getLdapUsers({ id: params.id })
        } catch (e) {
            error = await stringifyError(e)
        }
    }

    let filteredUsers = $derived(
        searchTerm
            ? users.filter(
                  u =>
                      u.username
                          .toLowerCase()
                          .includes(searchTerm.toLowerCase()) ||
                      u.email
                          ?.toLowerCase()
                          .includes(searchTerm.toLowerCase()) ||
                      u.displayName
                          ?.toLowerCase()
                          .includes(searchTerm.toLowerCase()),
              )
            : users,
    )

    async function batchImport() {
        error = null
        success = null
        try {
            await api.importLdapUsers({
                id: params.id,
                importLdapUsersRequest: {
                    dns: selectedUserDns,
                },
            })
            await loadUsers()
            success = `Successfully imported ${selectedUserDns.length} users.`
            selectedUserDns = []
        } catch (e) {
            error = await stringifyError(e)
        }
    }
</script>

<Loadable promise={load()}>
    {#if server}
        <div class="ldap-users-page">
            <PageHeader
                title="Import users"
                subtitle="Pick directory users to create as Warpgate users from {server.name}."
            >
                {#snippet back()}
                    <a href="/config/ldap-servers/{server?.id}" use:link>
                        <ArrowLeft size={16} />
                        {server?.name}
                    </a>
                {/snippet}
            </PageHeader>

            {#if error}
                <Alert color="danger">{error}</Alert>
            {/if}
            {#if success}
                <Alert color="success">{success}</Alert>
            {/if}

            {#if users.length === 0}
                <div class="empty">
                    <EmptyState
                        title="No users loaded"
                        hint="Fetch the users matching this server's query filter"
                    />
                    <AsyncButton color="primary" click={loadUsers}>
                        <RefreshCw size={16} />
                        Load users from LDAP
                    </AsyncButton>
                </div>
            {:else}
                <div class="toolbar">
                    <div class="search">
                        <Search size={16} />
                        <input
                            type="text"
                            class="form-control"
                            placeholder="Search users..."
                            bind:value={searchTerm}
                        >
                    </div>
                    <AsyncButton
                        color="primary"
                        click={batchImport}
                        disabled={selectedUserDns.length === 0}
                    >
                        <UserPlus size={16} />
                        Import {selectedUserDns.length} selected
                    </AsyncButton>
                    <AsyncButton class="btn-icon" click={loadUsers}>
                        <RefreshCw size={16} />
                    </AsyncButton>
                </div>

                <div class="count">
                    {filteredUsers.length}
                    users
                    {searchTerm ? `(filtered from ${users.length})` : ''}
                </div>

                <ListSurface>
                    <div class="list-group">
                        {#each filteredUsers as user (user.dn)}
                            <label
                                class="list-group-item list-group-item-action"
                            >
                                <input
                                    type="checkbox"
                                    class="form-check-input m-0"
                                    bind:group={selectedUserDns}
                                    value={user.dn}
                                    aria-label="Select user"
                                >
                                <div class="row-lead">
                                    <Avatar
                                        name={user.displayName || user.username}
                                        accent={selectedUserDns.includes(
                                            user.dn,
                                        )}
                                    />
                                    <div class="row-text">
                                        <span class="row-title">
                                            {user.username}
                                            {#if user.displayName &&
                                                user.displayName !==
                                                    user.username}
                                                <span class="display-name"
                                                    >{user.displayName}</span
                                                >
                                            {/if}
                                        </span>
                                        <span class="row-sub" title={user.dn}>
                                            {#if user.email}
                                                {user.email}
                                                ·
                                            {/if}
                                            {user.dn}
                                        </span>
                                    </div>
                                </div>
                                {#if selectedUserDns.includes(user.dn)}
                                    <StatusPill tone="accent"
                                        >Selected</StatusPill
                                    >
                                {/if}
                            </label>
                        {/each}
                    </div>
                </ListSurface>
            {/if}
        </div>
    {/if}
</Loadable>

<style lang="scss">
    .ldap-users-page {
        display: flex;
        flex-direction: column;
        min-width: 0;
    }

    .empty {
        display: flex;
        flex-direction: column;
        align-items: center;
        margin-bottom: 2rem;
    }

    .toolbar {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px;
        margin-bottom: 10px;
    }

    .search {
        position: relative;
        flex: 1 1 240px;
        min-width: 0;
        color: var(--wg-muted);

        :global(svg) {
            position: absolute;
            left: 12px;
            top: 50%;
            transform: translateY(-50%);
            pointer-events: none;
        }

        input {
            height: 42px;
            padding-left: 36px;
        }
    }

    .count {
        font-size: 13px;
        color: var(--wg-muted);
        margin-bottom: 10px;
    }

    label.list-group-item {
        cursor: pointer;
        flex-wrap: nowrap;
    }

    .display-name {
        font-weight: 400;
        color: var(--wg-muted);
        margin-left: 4px;
    }
</style>
