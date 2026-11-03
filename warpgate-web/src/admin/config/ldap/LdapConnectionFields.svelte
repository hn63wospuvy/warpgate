<script lang="ts">
    import { FormGroup, Input } from '@sveltestrap/sveltestrap'
    import { LdapUsernameAttribute, type Tls } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import TlsConfiguration from 'admin/TlsConfiguration.svelte'

    interface Props {
        host: string
        port: number
        bindDn: string
        bindPassword: string
        tls: Tls
        userFilter: string
        passwordPlaceholder?: string
        passwordRequired?: boolean
        usernameAttribute: LdapUsernameAttribute
        sshKeyAttribute: string
        uuidAttribute: string
    }

    let {
        host = $bindable(),
        port = $bindable(),
        bindDn = $bindable(),
        bindPassword = $bindable(),
        usernameAttribute = $bindable(),
        sshKeyAttribute = $bindable(),
        uuidAttribute = $bindable(),
        tls = $bindable(),
        userFilter = $bindable(),
        passwordPlaceholder = undefined,
        passwordRequired = true,
    }: Props = $props()

    const usernameAttributeOptions = [
        { value: LdapUsernameAttribute.Cn, name: 'CN' },
        { value: LdapUsernameAttribute.Email, name: 'E-mail' },
        {
            value: LdapUsernameAttribute.UserPrincipalName,
            name: 'User principal name',
        },
        {
            value: LdapUsernameAttribute.SamAccountName,
            name: 'SAM account name',
        },
        { value: LdapUsernameAttribute.Uid, name: 'UID' },
    ]
</script>

<Section id="connection" title="Connection">
    <div class="grid host-grid">
        <FormGroup floating label="Host" class="mb-0 span-2">
            <Input class="mono" bind:value={host} required />
        </FormGroup>
        <FormGroup floating label="Port" class="mb-0">
            <Input class="mono" bind:value={port} type="number" required />
        </FormGroup>
    </div>
    <TlsConfiguration bind:value={tls} />
</Section>

<Section
    id="directory"
    title="Directory"
    description="How Warpgate binds to the directory and finds users in it."
>
    <div class="grid">
        <FormGroup floating label="Bind username / DN" class="mb-0">
            <Input class="mono" bind:value={bindDn} required />
        </FormGroup>
        <FormGroup floating label="Bind password" class="mb-0">
            <Input
                type="password"
                bind:value={bindPassword}
                placeholder={passwordPlaceholder}
                required={passwordRequired}
            />
        </FormGroup>
        <FormGroup floating label="User query filter" class="mb-0">
            <Input class="mono" bind:value={userFilter} />
        </FormGroup>
        <FormGroup
            floating
            label="LDAP attribute to read usernames from"
            class="mb-0"
        >
            <select class="form-control" bind:value={usernameAttribute}>
                {#each usernameAttributeOptions as item (item.value)}
                    <option value={item.value}>{item.name}</option>
                {/each}
            </select>
        </FormGroup>
        <FormGroup
            floating
            label="LDAP attribute to read SSH keys from"
            class="mb-0"
        >
            <Input
                class="mono"
                bind:value={sshKeyAttribute}
                placeholder="sshPublicKey"
            />
        </FormGroup>
        <FormGroup floating label="LDAP object UUID attribute" class="mb-0">
            <Input
                class="mono"
                bind:value={uuidAttribute}
                placeholder="Automatic (objectGUID / entryUUID)"
            />
        </FormGroup>
    </div>
</Section>

<style>
    .grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
        gap: 14px;
    }

    .host-grid {
        grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    }

    .grid :global(.span-2) {
        grid-column: span 2;
    }

    @media (max-width: 480px) {
        .grid :global(.span-2) {
            grid-column: auto;
        }
    }
</style>
