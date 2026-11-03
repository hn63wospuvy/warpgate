<script lang="ts">
    import { ArrowLeft } from '@lucide/svelte'
    import { Alert, Button, FormGroup } from '@sveltestrap/sveltestrap'
    import Segmented from 'admin/config/ui/Segmented.svelte'
    import {
        api,
        RdpTargetCompression,
        RdpTlsSecurity,
        type TargetGroup,
        type TargetOptions,
        TlsMode,
    } from 'admin/lib/api'
    import Section from 'admin/lib/Section.svelte'
    import { adminPermissions } from 'admin/lib/store'
    import { DEFAULT_PORTS } from 'admin/lib/targetAddress'
    import { stringifyError } from 'common/errors'
    import StickyActionBar from 'common/StickyActionBar.svelte'
    import { kindIcon, kindLabel } from 'common/ui/kinds'
    import PageHeader from 'common/ui/PageHeader.svelte'
    import { TargetKind } from 'gateway/lib/api'
    import { serverInfo } from 'gateway/lib/store'
    import { onMount } from 'svelte'
    import { link, replace } from 'svelte-spa-router'
    import FieldGrid from './FieldGrid.svelte'
    import { KIND_CHOICES } from './kindChoices'

    interface Props {
        params: { kind: string }
    }

    let { params }: Props = $props()

    const kindOptions = KIND_CHOICES.map(k => ({
        value: k.value,
        label: kindLabel(k.value),
        icon: kindIcon(k.value),
    }))
    const kindChoice = $derived(KIND_CHOICES.find(k => k.value === params.kind))
    const nameHint = $derived.by(() => {
        const example = `${$serverInfo?.username ?? 'alice'}:${name || 'target'}`
        if (params.kind === TargetKind.Ssh) {
            return `Used in SSH usernames, e.g. ${example}`
        }
        if (
            params.kind === TargetKind.MySql ||
            params.kind === TargetKind.Postgres
        ) {
            return `Used in database usernames, e.g. ${example}`
        }
        return undefined
    })

    let error: string | null = $state(null)
    let name = $state('')
    let groups: TargetGroup[] = $state([])
    let selectedGroupId: string | undefined = $state()

    async function create() {
        try {
            const options: TargetOptions | undefined = {
                Ssh: {
                    kind: TargetKind.Ssh,
                    host: '192.168.0.1',
                    port: DEFAULT_PORTS.Ssh,
                    username: 'root',
                    allowInsecureAlgos: false,
                    auth: {
                        kind: 'PublicKey' as const,
                    },
                },
                Http: {
                    kind: TargetKind.Http,
                    url: 'http://192.168.0.1',
                    tls: {
                        mode: TlsMode.Preferred,
                        verify: true,
                    },
                    headers: {},
                },
                MySql: {
                    kind: TargetKind.MySql,
                    host: '192.168.0.1',
                    port: DEFAULT_PORTS.MySql,
                    tls: {
                        mode: TlsMode.Required,
                        verify: true,
                    },
                    username: 'root',
                    auth: {
                        kind: 'Password' as const,
                        password: '',
                    },
                },
                Postgres: {
                    kind: TargetKind.Postgres,
                    host: '192.168.0.1',
                    port: DEFAULT_PORTS.Postgres,
                    tls: {
                        mode: TlsMode.Required,
                        verify: true,
                    },
                    username: 'postgres',
                    protocolVersion: '3.2' as const,
                    auth: {
                        kind: 'Password' as const,
                        password: '',
                    },
                },
                Kubernetes: {
                    kind: TargetKind.Kubernetes,
                    clusterUrl: 'https://kubernetes.example.com:6443',
                    tls: {
                        mode: TlsMode.Preferred,
                        verify: true,
                    },
                    auth: {
                        kind: 'Certificate' as const,
                        certificate: '',
                        privateKey: '',
                    },
                },
                Vnc: {
                    kind: TargetKind.Vnc,
                    host: '192.168.0.1',
                    port: DEFAULT_PORTS.Vnc,
                    auth: {
                        kind: 'None' as const,
                    },
                },
                Rdp: {
                    kind: TargetKind.Rdp,
                    host: '192.168.0.1',
                    port: DEFAULT_PORTS.Rdp,
                    username: 'Administrator',
                    auth: {
                        kind: 'Password' as const,
                        password: '',
                    },
                    verifyTls: false,
                    interactiveLogon: false,
                    tlsSecurity: RdpTlsSecurity.Tls12,
                    compression: RdpTargetCompression.Remotefx,
                },
            }[params.kind]
            if (!options) {
                return
            }
            const target = await api.createTarget({
                targetDataRequest: {
                    name,
                    options,
                    groupId: selectedGroupId,
                    requireApproval: false,
                    ticketRequestsDisabled: false,
                    ticketRequireApproval: false,
                },
            })
            replace(`/config/targets/${target.id}`)
        } catch (err) {
            error = await stringifyError(err)
        }
    }

    onMount(async () => {
        try {
            groups = await api.listTargetGroups()
        } catch (err) {
            error = await stringifyError(err)
        }
    })
</script>

<div class="create-target">
    <PageHeader
        title="Add a target"
        subtitle="You can configure the connection and access after creating it."
    >
        {#snippet back()}
            <a href="/config/targets" use:link>
                <ArrowLeft size={16} />
                Target configuration
            </a>
        {/snippet}
    </PageHeader>

    {#if !$adminPermissions.targetsCreate}
        <Alert color="warning">
            You do not have permission to create targets.
        </Alert>
    {/if}
    {#if error}
        <Alert color="danger">{error}</Alert>
    {/if}

    <form
        onsubmit={e => {
            e.preventDefault()
            create()
        }}
    >
        <Section id="kind" title="Type">
            <Segmented
                options={kindOptions}
                value={params.kind as TargetKind}
                onchange={kind => replace(`/config/targets/create/${kind}`)}
                ariaLabel="Target type"
            />
            {#if kindChoice}
                <div class="kind-hint">{kindChoice.description}</div>
            {:else}
                <div class="kind-hint">Choose a target type.</div>
            {/if}
        </Section>

        <Section id="general" title="General">
            <FieldGrid min={220}>
                <FormGroup floating label="Name">
                    <!-- svelte-ignore a11y_autofocus -->
                    <input
                        class="form-control mono"
                        autofocus
                        required
                        bind:value={name}
                    >
                    {#if nameHint}
                        <small class="form-text">{nameHint}</small>
                    {/if}
                </FormGroup>

                {#if groups.length > 0}
                    <FormGroup floating label="Group">
                        <select
                            class="form-control"
                            bind:value={selectedGroupId}
                        >
                            <option value={undefined}>No group</option>
                            {#each groups as group (group.id)}
                                <option value={group.id}>{group.name}</option>
                            {/each}
                        </select>
                    </FormGroup>
                {/if}
            </FieldGrid>
        </Section>

        <StickyActionBar>
            <a class="btn btn-secondary" href="/config/targets" use:link>
                Cancel
            </a>
            <Button
                color="primary"
                type="submit"
                disabled={!$adminPermissions.targetsCreate || !kindChoice}
            >
                Create target
            </Button>
        </StickyActionBar>
    </form>
</div>

<style lang="scss">
    .create-target {
        max-width: 780px;
        min-width: 0;
    }

    .kind-hint {
        font-size: 14px;
        color: var(--wg-muted);
    }
</style>
