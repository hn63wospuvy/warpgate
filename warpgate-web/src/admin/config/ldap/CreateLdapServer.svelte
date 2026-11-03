<script lang="ts">
    import { ArrowLeft, CircleCheck, CircleX, PlugZap } from '@lucide/svelte'
    import { Alert, FormGroup, Input } from '@sveltestrap/sveltestrap'
    import {
        api,
        LdapUsernameAttribute,
        type Tls,
        TlsMode,
    } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { reloadServerInfo } from 'gateway/lib/store'
    import { link, push } from 'svelte-spa-router'
    import { defaultLdapPortForTlsMode, testLdapConnection } from './common'
    import LdapConnectionFields from './LdapConnectionFields.svelte'

    let name = $state('')
    let host = $state('')
    let port = $state(389)
    let bindDn = $state('')
    let bindPassword = $state('')
    let userFilter = $state('(objectClass=person)')
    let enabled = $state(true)
    let autoLinkSsoUsers = $state(false)
    let description = $state('')
    let usernameAttribute = $state(LdapUsernameAttribute.Cn)
    let sshKeyAttribute = $state('sshPublicKey')
    let uuidAttribute = $state('')
    let error = $state<string | null>(null)
    let tls: Tls = $state({
        mode: TlsMode.Preferred,
        verify: true,
    })
    let testResult = $state<{
        success: boolean
        message: string
        baseDns?: string[]
    } | null>(null)

    // Auto-update port based on TLS mode
    $effect(() => {
        port = defaultLdapPortForTlsMode(tls.mode)
    })

    async function testConnection() {
        error = null
        testResult = null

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

    async function create() {
        error = null

        try {
            const result = await api.createLdapServer({
                createLdapServerRequest: {
                    name,
                    host,
                    port,
                    bindDn,
                    bindPassword,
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

            reloadServerInfo() // update hasLdap flag
            push(`/config/ldap-servers/${result.id}`)
        } catch (e) {
            error = await stringifyError(e)
        }
    }
</script>

<div class="ldap-form-page">
    <PageHeader
        title="Add an LDAP server"
        subtitle="Test the connection before saving to discover the base DNs."
    >
        {#snippet back()}
            <a href="/config/ldap-servers" use:link>
                <ArrowLeft size={16} />
                LDAP servers
            </a>
        {/snippet}
    </PageHeader>

    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <form
        onsubmit={e => {
            e.preventDefault()
            create()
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
        />

        {#if testResult}
            <Alert color={testResult.success ? 'success' : 'danger'}>
                <div class="test-result">
                    {#if testResult.success}
                        <CircleCheck size={16} />
                    {:else}
                        <CircleX size={16} />
                    {/if}
                    <div>
                        {testResult.message}
                        {#if testResult.baseDns &&
                            testResult.baseDns.length > 0}
                            <div class="mt-2">
                                <strong>Discovered base DNs:</strong>
                                <ul class="mb-0 mt-1">
                                    {#each testResult.baseDns as dn (dn)}
                                        <li><code>{dn}</code></li>
                                    {/each}
                                </ul>
                            </div>
                        {/if}
                    </div>
                </div>
            </Alert>
        {/if}

        <StickyActionBar>
            {#snippet start()}
                <AsyncButton type="button" click={testConnection}>
                    <PlugZap size={16} />
                    Test connection
                </AsyncButton>
            {/snippet}
            <AsyncButton type="submit" color="primary" click={create}>
                Create
            </AsyncButton>
        </StickyActionBar>
    </form>
</div>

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
