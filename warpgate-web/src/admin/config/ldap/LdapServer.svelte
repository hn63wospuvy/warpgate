<script lang="ts">
    import {
        ArrowLeft,
        CircleCheck,
        CircleX,
        PlugZap,
        UserPlus,
    } from '@lucide/svelte'
    import { Alert, FormGroup, Input } from '@sveltestrap/sveltestrap'
    import {
        api,
        type LdapServerResponse,
        LdapUsernameAttribute,
        type Tls,
        TlsMode,
    } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import Loadable from 'common/Loadable.svelte'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { link, push } from 'svelte-spa-router'
    import { defaultLdapPortForTlsMode, testLdapConnection } from './common'
    import LdapConnectionFields from './LdapConnectionFields.svelte'

    interface Props {
        params: { id: string }
    }

    let { params }: Props = $props()

    let server = $state<LdapServerResponse | null>(null)
    let name = $state('')
    let host = $state('')
    let port = $state(389)
    let bindDn = $state('')
    let bindPassword = $state('')
    let userFilter = $state('')
    let baseDns = $state<string[]>([])
    let tls: Tls = $state({
        mode: TlsMode.Preferred,
        verify: true,
    })
    let enabled = $state(true)
    let autoLinkSsoUsers = $state(false)
    let description = $state('')
    let usernameAttribute = $state<LdapUsernameAttribute>(
        LdapUsernameAttribute.Cn,
    )
    let sshKeyAttribute = $state('sshPublicKey')
    let uuidAttribute = $state('')
    let error = $state<string | null>(null)
    let testResult = $state<{ success: boolean; message: string } | null>(null)
    let isLoaded = $state(false)

    // The port follows the TLS mode only when the mode is changed here. Loading the server
    // must keep its stored port, which may well be custom (e.g. Global Catalog on 3268).
    let portFollowsMode: TlsMode | undefined
    $effect(() => {
        if (!isLoaded) {
            return
        }
        if (portFollowsMode !== undefined && tls.mode !== portFollowsMode) {
            port = defaultLdapPortForTlsMode(tls.mode)
        }
        portFollowsMode = tls.mode
    })

    async function load() {
        const result = await api.getLdapServer({ id: params.id })
        server = result
        name = result.name
        host = result.host
        port = result.port
        bindDn = result.bindDn
        userFilter = result.userFilter
        baseDns = result.baseDns || []
        tls = { mode: result.tlsMode, verify: result.tlsVerify }
        enabled = result.enabled
        autoLinkSsoUsers = result.autoLinkSsoUsers
        description = result.description || ''
        sshKeyAttribute = result.sshKeyAttribute || 'sshPublicKey'
        uuidAttribute = result.uuidAttribute || ''
        usernameAttribute = result.usernameAttribute
        isLoaded = true
    }

    async function testConnection() {
        error = null
        testResult = null

        if (!bindPassword) {
            error = 'Password is required to test the connection'
            return
        }

        try {
            testResult = await testLdapConnection({
                host,
                port,
                bindDn,
                bindPassword,
                tlsMode: tls.mode,
                tlsVerify: tls.verify,
            })
        } catch (e) {
            error = await stringifyError(e)
        }
    }

    async function save() {
        error = null

        try {
            await api.updateLdapServer({
                id: params.id,
                updateLdapServerRequest: {
                    name,
                    host,
                    port,
                    bindDn,
                    bindPassword: bindPassword || undefined,
                    userFilter,
                    tlsMode: tls.mode,
                    tlsVerify: tls.verify,
                    enabled,
                    autoLinkSsoUsers,
                    description: description || undefined,
                    usernameAttribute,
                    sshKeyAttribute,
                    uuidAttribute,
                },
            })
            await load()
            bindPassword = ''
        } catch (e) {
            error = await stringifyError(e)
        }
    }

    async function remove() {
        if (!confirm('Are you sure you want to delete this LDAP server?')) {
            return
        }

        try {
            await api.deleteLdapServer({ id: params.id })
            push('/config/ldap-servers')
        } catch (e) {
            error = await stringifyError(e)
        }
    }

    async function importUsers() {
        await save()
        push(`/config/ldap-servers/${params.id}/users`)
    }
</script>

<Loadable promise={load()}>
    <div class="ldap-form-page">
        <PageHeader title={name || 'LDAP server'} subtitle="LDAP server">
            {#snippet back()}
                <a href="/config/ldap-servers" use:link>
                    <ArrowLeft size={16} />
                    LDAP servers
                </a>
            {/snippet}
            {#snippet actions()}
                <AsyncButton type="button" click={importUsers}>
                    <UserPlus size={16} />
                    Import users
                </AsyncButton>
            {/snippet}
        </PageHeader>

        <form
            onsubmit={e => {
                e.preventDefault()
                save()
            }}
        >
            <Section id="general" title="General">
                <div class="grid">
                    <FormGroup floating label="Name" class="mb-0">
                        <Input bind:value={name} required />
                    </FormGroup>
                    <FormGroup floating label="Description" class="mb-0">
                        <Input bind:value={description} />
                    </FormGroup>
                </div>
            </Section>

            <LdapConnectionFields
                bind:host
                bind:port
                bind:bindDn
                bind:bindPassword
                bind:tls
                bind:userFilter
                bind:usernameAttribute
                bind:sshKeyAttribute
                bind:uuidAttribute
                passwordPlaceholder="Keep current password"
                passwordRequired={false}
            />

            {#if baseDns.length > 0}
                <Section
                    id="base-dns"
                    title="Base DNs"
                    description="Discovered from the directory."
                >
                    <div class="dn-list">
                        {#each baseDns as dn (dn)}
                            <code>{dn}</code>
                        {/each}
                    </div>
                </Section>
            {/if}

            <!-- <div class="mt-4">
                <div class="form-check form-switch">
                    <input
                        class="form-check-input"
                        type="checkbox"
                        id="enabled"
                        bind:checked={enabled}
                    />
                    <label class="form-check-label" for="enabled">
                        Enabled
                    </label>
                </div>
            </div> -->

            <Section id="sso" title="Single sign-on">
                <div>
                    <div class="form-check form-switch mb-1">
                        <input
                            class="form-check-input"
                            type="checkbox"
                            id="autoLinkSsoUsers"
                            bind:checked={autoLinkSsoUsers}
                        >
                        <label class="form-check-label" for="autoLinkSsoUsers">
                            Auto-link SSO users
                        </label>
                    </div>
                    <div class="form-text">
                        Automatically link SSO users to their LDAP accounts when
                        they log in
                    </div>
                </div>
            </Section>

            {#if testResult}
                <Alert color={testResult.success ? 'success' : 'danger'}>
                    <div class="test-result">
                        {#if testResult.success}
                            <CircleCheck size={16} />
                        {:else}
                            <CircleX size={16} />
                        {/if}
                        {testResult.message}
                    </div>
                </Alert>
            {/if}

            {#if error}
                <Alert color="danger">{error}</Alert>
            {/if}

            <StickyActionBar>
                {#snippet start()}
                    <AsyncButton type="button" click={testConnection}>
                        <PlugZap size={16} />
                        Test connection
                    </AsyncButton>
                {/snippet}
                <AsyncButton type="button" color="danger" click={remove}>
                    Remove
                </AsyncButton>
                <AsyncButton type="button" color="primary" click={save}>
                    Save changes
                </AsyncButton>
            </StickyActionBar>
        </form>
    </div>
</Loadable>

<style>
    .ldap-form-page {
        width: 100%;
        max-width: 780px;
        min-width: 0;
    }

    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
        gap: 14px;
    }

    .dn-list {
        display: flex;
        flex-direction: column;
        gap: 6px;
        align-items: flex-start;
    }

    .dn-list code {
        max-width: 100%;
        overflow-wrap: anywhere;
    }

    .test-result {
        display: flex;
        gap: 8px;
        align-items: flex-start;
    }

    .test-result :global(svg) {
        flex: none;
        margin-top: 2px;
    }
</style>
