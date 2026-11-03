<script lang="ts">
    import type {
        LdapServerResponse,
        User,
        UserRoleAssignmentResponse,
    } from 'admin/lib/api'
    import { link } from 'svelte-spa-router'
    import Avatar from '../ui/Avatar.svelte'
    import StatusPill from '../ui/StatusPill.svelte'
    import Tag from '../ui/Tag.svelte'

    interface Props {
        user: User
        ldapServer?: LdapServerResponse
        locked: boolean
        loadRoles: (id: string) => Promise<UserRoleAssignmentResponse[]>
    }

    const { user, ldapServer, locked, loadRoles }: Props = $props()

    let roles = $state<UserRoleAssignmentResponse[]>()

    $effect(() => {
        const id = user.id
        loadRoles(id).then(r => {
            if (id === user.id) {
                roles = r.filter(a => a.isActive)
            }
        })
    })

    const signIn = $derived.by(() => {
        if (user.ldapServerId) {
            return `LDAP${ldapServer ? ` · ${ldapServer.name}` : ''}`
        }
        return ''
    })
</script>

<a
    class="list-group-item list-group-item-action"
    href="/config/users/{user.id}"
    use:link
>
    <div class="row-lead">
        <Avatar name={user.username} />
        <div class="row-text">
            <div class="row-title">{user.username}</div>
            {#if user.description}
                <div class="row-desc">{user.description}</div>
            {/if}
        </div>
    </div>
    <div class="row-chips">
        {#each roles ?? [] as role (role.id)}
            <Tag
                title={role.expiresAt
                    ? `Expires ${role.expiresAt.toLocaleString()}`
                    : undefined}
                >{role.name}</Tag
            >
        {/each}
    </div>
    {#if signIn}
        <div class="row-meta">{signIn}</div>
    {/if}
    {#if locked}
        <StatusPill tone="warn" title="Locked by login protection">
            Locked
        </StatusPill>
    {:else}
        <StatusPill tone="ok">Active</StatusPill>
    {/if}
</a>
