<script lang="ts" module>
    export type ExistingCredential =
        | ({
              kind: typeof CredentialKind.Password
          } & ExistingPasswordCredential)
        | ({ kind: typeof CredentialKind.Sso } & ExistingSsoCredential)
        | ({
              kind: typeof CredentialKind.PublicKey
          } & ExistingPublicKeyCredential)
        | ({
              kind: typeof CredentialKind.Certificate
          } & ExistingCertificateCredential)
        | ({ kind: typeof CredentialKind.Totp } & ExistingOtpCredential)
</script>

<script lang="ts">
    import {
        Building2,
        FileBadge,
        KeyRound,
        Lock,
        Pencil,
        Plus,
        Smartphone,
        Trash,
    } from '@lucide/svelte'
    import {
        api,
        CredentialKind,
        type ExistingCertificateCredential,
        type ExistingOtpCredential,
        type ExistingPasswordCredential,
        type ExistingPublicKeyCredential,
        type ExistingSsoCredential,
        type ParameterValues,
        type UserRequireCredentialsPolicy,
    } from 'admin/lib/api'
    import { adminPermissions } from 'admin/lib/store'
    import CredentialUsedStateBadge from 'common/CredentialUsedStateBadge.svelte'
    import Loadable from 'common/Loadable.svelte'
    import {
        abbreviatePublicKey,
        getEffectivePossibleCredentials,
    } from 'common/protocols'
    import type { LucideIcon } from 'common/ui/kinds'
    import CertificateCredentialModal from '../../CertificateCredentialModal.svelte'
    import CreateOtpModal from '../../CreateOtpModal.svelte'
    import CreatePasswordModal from '../../CreatePasswordModal.svelte'
    import PublicKeyCredentialModal from '../../PublicKeyCredentialModal.svelte'
    import SsoCredentialModal from '../../SsoCredentialModal.svelte'
    import AuthPolicyEditor from './AuthPolicyEditor.svelte'

    interface Props {
        userId: string
        username: string
        credentialPolicy: UserRequireCredentialsPolicy
        ldapLinked?: boolean
    }
    let {
        userId,
        username,
        credentialPolicy = $bindable(),
        ldapLinked = false,
    }: Props = $props()

    let credentials: ExistingCredential[] = $state([])
    let globalParameters: ParameterValues | undefined = $state()

    let creatingPassword = $state(false)
    let creatingOtp = $state(false)
    let editingSsoCredential = $state(false)
    let editingSsoCredentialInstance: ExistingSsoCredential | null =
        $state(null)
    let editingPublicKeyCredential = $state(false)
    let editingPublicKeyCredentialInstance: ExistingPublicKeyCredential | null =
        $state(null)
    let editingCertificateCredential = $state(false)

    const loadPromise = load()

    async function load() {
        await Promise.all([
            loadPasswords(),
            loadSso(),
            loadPublicKeys(),
            loadCertificates(),
            loadOtp(),
            loadParameters(),
        ])
    }

    async function loadParameters() {
        globalParameters = await api.getParameters({})
    }

    async function loadPasswords() {
        credentials.push(
            ...(await api.getPasswordCredentials({ userId })).map(c => ({
                kind: CredentialKind.Password,
                ...c,
            })),
        )
    }

    async function loadSso() {
        credentials.push(
            ...(await api.getSsoCredentials({ userId })).map(c => ({
                kind: CredentialKind.Sso,
                ...c,
            })),
        )
    }

    async function loadPublicKeys() {
        credentials.push(
            ...(await api.getPublicKeyCredentials({ userId })).map(c => ({
                kind: CredentialKind.PublicKey,
                ...c,
            })),
        )
    }

    async function loadCertificates() {
        credentials.push(
            ...(await api.getCertificateCredentials({ userId })).map(c => ({
                kind: CredentialKind.Certificate,
                ...c,
            })),
        )
    }

    async function loadOtp() {
        credentials.push(
            ...(await api.getOtpCredentials({ userId })).map(c => ({
                kind: CredentialKind.Totp,
                ...c,
            })),
        )
    }

    async function deleteCredential(credential: ExistingCredential) {
        if (credential.kind === CredentialKind.Certificate) {
            if (
                !confirm(
                    'Permanently revoke certificate? This cannot be undone.',
                )
            ) {
                return
            }
        }

        credentials = credentials.filter(c => c !== credential)

        if (credential.kind === CredentialKind.Password) {
            await api.deletePasswordCredential({
                id: credential.id,
                userId,
            })
        }
        if (credential.kind === CredentialKind.Sso) {
            await api.deleteSsoCredential({
                id: credential.id,
                userId,
            })
        }
        if (credential.kind === CredentialKind.PublicKey) {
            await api.deletePublicKeyCredential({
                id: credential.id,
                userId,
            })
        }
        if (credential.kind === CredentialKind.Certificate) {
            await api.revokeCertificateCredential({
                id: credential.id,
                userId,
            })
        }
        if (credential.kind === CredentialKind.Totp) {
            await api.deleteOtpCredential({
                id: credential.id,
                userId,
            })
        }
    }

    async function createPassword(password: string) {
        const credential = await api.createPasswordCredential({
            userId,
            newPasswordCredential: {
                password,
            },
        })
        credentials.push({
            kind: CredentialKind.Password,
            ...credential,
        })
    }

    async function createOtp(secretKey: number[]) {
        const credential = await api.createOtpCredential({
            userId,
            newOtpCredential: {
                secretKey,
            },
        })
        credentials.push({
            kind: CredentialKind.Totp,
            ...credential,
        })

        // Automatically set up a 2FA policy when adding an OTP
        for (const protocol of ['http', 'ssh'] as ('http' | 'ssh')[]) {
            for (const ck of [
                CredentialKind.Password,
                CredentialKind.PublicKey,
            ]) {
                const effectiveCreds = getEffectivePossibleCredentials(
                    protocol,
                    globalParameters,
                )
                if (
                    !credentialPolicy[protocol] &&
                    credentials.some(x => x.kind === ck) &&
                    effectiveCreds.has(ck)
                ) {
                    credentialPolicy = {
                        ...(credentialPolicy ?? {}),
                        [protocol]: [ck, CredentialKind.Totp],
                    }
                }
            }
        }
    }

    async function saveSsoCredential(provider: string | null, email: string) {
        if (editingSsoCredentialInstance) {
            editingSsoCredentialInstance.provider = provider ?? undefined
            editingSsoCredentialInstance.email = email
            await api.updateSsoCredential({
                userId,
                id: editingSsoCredentialInstance.id,
                newSsoCredential: editingSsoCredentialInstance,
            })
        } else {
            const credential = await api.createSsoCredential({
                userId,
                newSsoCredential: {
                    provider: provider ?? undefined,
                    email,
                },
            })
            credentials.push({
                kind: CredentialKind.Sso,
                ...credential,
            })
        }
        editingSsoCredential = false
        editingSsoCredentialInstance = null
    }

    async function savePublicKeyCredential(
        label: string,
        opensshPublicKey: string,
    ) {
        if (editingPublicKeyCredentialInstance) {
            editingPublicKeyCredentialInstance.label = label
            editingPublicKeyCredentialInstance.opensshPublicKey =
                opensshPublicKey
            await api.updatePublicKeyCredential({
                userId,
                id: editingPublicKeyCredentialInstance.id,
                newPublicKeyCredential: editingPublicKeyCredentialInstance,
            })
        } else {
            const credential = await api.createPublicKeyCredential({
                userId,
                newPublicKeyCredential: {
                    label,
                    opensshPublicKey,
                },
            })
            credentials.push({
                kind: CredentialKind.PublicKey,
                ...credential,
            })
        }
        editingPublicKeyCredential = false
        editingPublicKeyCredentialInstance = null
    }

    async function saveCertificateCredential(
        label: string,
        publicKeyPem: string,
    ) {
        const response = await api.issueCertificateCredential({
            userId,
            issueCertificateCredentialRequest: {
                label,
                publicKeyPem,
            },
        })

        credentials.push({
            kind: CredentialKind.Certificate,
            ...response.credential,
        })

        return response
    }

    interface MethodKind {
        kind: CredentialKind
        icon: LucideIcon
        label: string
        addLabel: string
        add: () => void
        /** Why adding/editing is unavailable, if it is */
        lockedReason?: string
    }

    const methodKinds: MethodKind[] = $derived([
        {
            kind: CredentialKind.Password,
            icon: Lock,
            label: 'Password',
            addLabel: 'Set',
            add: () => (creatingPassword = true),
        },
        {
            kind: CredentialKind.Totp,
            icon: Smartphone,
            label: 'One-time password',
            addLabel: 'Enroll',
            add: () => (creatingOtp = true),
        },
        {
            kind: CredentialKind.PublicKey,
            icon: KeyRound,
            label: 'SSH public keys',
            addLabel: 'Add key',
            add: () => {
                if (ldapLinked) {
                    return
                }
                editingPublicKeyCredentialInstance = null
                editingPublicKeyCredential = true
            },
            lockedReason: ldapLinked
                ? 'Public key credentials are loaded from LDAP'
                : undefined,
        },
        {
            kind: CredentialKind.Certificate,
            icon: FileBadge,
            label: 'Client certificates',
            addLabel: 'Issue',
            add: () => (editingCertificateCredential = true),
        },
        {
            kind: CredentialKind.Sso,
            icon: Building2,
            label: 'Single sign-on',
            addLabel: 'Link',
            add: () => {
                editingSsoCredentialInstance = null
                editingSsoCredential = true
            },
        },
    ])

    function ofKind(kind: CredentialKind): ExistingCredential[] {
        return credentials.filter(c => c.kind === kind)
    }

    function stateText(m: MethodKind): string {
        const n = ofKind(m.kind).length
        if (m.lockedReason && m.kind === CredentialKind.PublicKey) {
            return n ? `${n} from LDAP` : 'Managed by LDAP'
        }
        switch (m.kind) {
            case CredentialKind.Password:
                return n ? (n === 1 ? 'Set' : `${n} passwords set`) : 'Not set'
            case CredentialKind.Totp:
                return n
                    ? n === 1
                        ? 'Enrolled'
                        : `${n} devices`
                    : 'Not enrolled'
            case CredentialKind.PublicKey:
                return n ? `${n} key${n === 1 ? '' : 's'}` : 'No keys'
            case CredentialKind.Certificate:
                return n
                    ? `${n} certificate${n === 1 ? '' : 's'}`
                    : 'None issued'
            case CredentialKind.Sso:
                return n
                    ? `Linked to ${n} identit${n === 1 ? 'y' : 'ies'}`
                    : 'Not linked'
            default:
                return ''
        }
    }
</script>

<Loadable promise={loadPromise}>
    {#if credentials.length === 0}
        <div class="no-creds">
            This user has no credentials yet and cannot sign in.
        </div>
    {/if}

    <div class="methods">
        {#each methodKinds as m (m.kind)}
            {@const items = ofKind(m.kind)}
            <div class="method">
                <span class="method-icon"><m.icon size={17} /></span>
                <div class="method-text">
                    <div class="method-label">{m.label}</div>
                    <div class="method-state">{stateText(m)}</div>
                </div>
                {#if $adminPermissions.usersEdit}
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm"
                        disabled={!!m.lockedReason}
                        title={m.lockedReason}
                        onclick={m.add}
                    >
                        <Plus size={14} />
                        {m.addLabel}
                    </button>
                {/if}
            </div>
            {#each items as credential (credential.id)}
                <div class="credential">
                    <div class="credential-text">
                        {#if credential.kind === CredentialKind.Password}
                            <div class="credential-label">Password</div>
                        {:else if credential.kind === CredentialKind.Totp}
                            <div class="credential-label">
                                Authenticator app
                            </div>
                        {:else if credential.kind === CredentialKind.PublicKey}
                            <div class="credential-label">
                                {credential.label}
                            </div>
                            <div class="credential-sub">
                                {abbreviatePublicKey(
                                    credential.opensshPublicKey,
                                )}
                            </div>
                        {:else if credential.kind ===
                            CredentialKind.Certificate}
                            <div class="credential-label">
                                {credential.label}
                            </div>
                            <div class="credential-sub">
                                SHA-256: {credential.fingerprint}
                            </div>
                        {:else if credential.kind === CredentialKind.Sso}
                            <div class="credential-label">
                                {credential.email}
                            </div>
                            <div class="credential-sub">
                                {credential.provider ?? 'Any provider'}
                            </div>
                        {/if}
                    </div>
                    {#if credential.kind === CredentialKind.PublicKey ||
                        credential.kind === CredentialKind.Certificate}
                        <CredentialUsedStateBadge {credential} />
                    {/if}
                    <div class="credential-actions">
                        {#if credential.kind === CredentialKind.PublicKey ||
                            credential.kind === CredentialKind.Sso}
                            <button
                                type="button"
                                class="btn btn-ghost btn-sm"
                                disabled={credential.kind ===
                                    CredentialKind.PublicKey &&
                                    (ldapLinked ||
                                        !$adminPermissions.usersEdit)}
                                onclick={e => {
                                    if (
                                        credential.kind === CredentialKind.Sso
                                    ) {
                                        editingSsoCredentialInstance =
                                            credential
                                        editingSsoCredential = true
                                    }
                                    if (
                                        credential.kind ===
                                        CredentialKind.PublicKey
                                    ) {
                                        editingPublicKeyCredentialInstance =
                                            credential
                                        editingPublicKeyCredential = true
                                    }
                                    e.preventDefault()
                                }}
                            >
                                <Pencil size={14} />
                                Change
                            </button>
                        {/if}
                        <button
                            type="button"
                            class="btn btn-ghost btn-sm remove"
                            disabled={credential.kind ===
                                CredentialKind.PublicKey &&
                                (ldapLinked || !$adminPermissions.usersEdit)}
                            onclick={e => {
                                deleteCredential(credential)
                                e.preventDefault()
                            }}
                        >
                            <Trash size={14} />
                            {credential.kind === CredentialKind.Certificate
                                ? 'Revoke'
                                : 'Remove'}
                        </button>
                    </div>
                </div>
            {/each}
        {/each}
    </div>

    <div class="policy">
        <div class="policy-heading">
            <div class="policy-title">Required credentials</div>
            <div class="policy-hint">
                Which sign-in methods this user must present, per protocol.
            </div>
        </div>
        <AuthPolicyEditor
            bind:value={credentialPolicy}
            existingCredentials={credentials}
            {globalParameters}
        />
    </div>
</Loadable>

{#if creatingPassword}
    <CreatePasswordModal
        bind:isOpen={creatingPassword}
        create={createPassword}
    />
{/if}

{#if creatingOtp}
    <CreateOtpModal bind:isOpen={creatingOtp} {username} create={createOtp} />
{/if}

{#if editingSsoCredential}
    <SsoCredentialModal
        bind:isOpen={editingSsoCredential}
        instance={editingSsoCredentialInstance}
        save={saveSsoCredential}
    />
{/if}

{#if editingPublicKeyCredential}
    <PublicKeyCredentialModal
        bind:isOpen={editingPublicKeyCredential}
        instance={editingPublicKeyCredentialInstance ?? undefined}
        save={savePublicKeyCredential}
    />
{/if}

{#if editingCertificateCredential}
    <CertificateCredentialModal
        bind:isOpen={editingCertificateCredential}
        save={saveCertificateCredential}
        {username}
        onClose={() => {
            editingCertificateCredential = false
        }}
    />
{/if}

<style lang="scss">
    .no-creds {
        padding: 10px 12px;
        border-radius: var(--wg-radius);
        background: var(--wg-warn-soft);
        color: var(--wg-text);
        font-size: 13px;
        margin-bottom: 12px;
    }

    .methods {
        border: 1px solid var(--wg-line);
        border-radius: 12px;
        overflow: hidden;
    }

    .method,
    .credential {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px 12px;
        padding: 12px 14px;
        border-bottom: 1px solid var(--wg-line);
        min-width: 0;
    }

    .methods > :last-child {
        border-bottom: 0;
    }

    .method-icon {
        display: grid;
        place-items: center;
        color: var(--wg-muted);
        flex: none;
    }

    .method-text,
    .credential-text {
        flex: 1 1 160px;
        min-width: 0;
    }

    .method-label {
        font: 500 14px var(--wg-sans);
    }

    .method-state {
        font-size: 12px;
        color: var(--wg-muted);
    }

    .credential {
        padding-left: 43px;
        background: color-mix(in oklch, var(--wg-surface2) 45%, transparent);
    }

    .credential-label {
        font: 500 13px var(--wg-sans);
        overflow-wrap: anywhere;
    }

    .credential-sub {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .credential-actions {
        display: flex;
        gap: 4px;
        margin-left: auto;
    }

    .remove:hover:not(:disabled) {
        color: var(--wg-danger);
    }

    .policy {
        margin-top: 20px;
        display: flex;
        flex-direction: column;
        gap: 12px;
    }

    .policy-title {
        font: 600 14px var(--wg-sans);
    }

    .policy-hint {
        font-size: 13px;
        color: var(--wg-muted);
    }

    @media (max-width: 480px) {
        .credential {
            padding-left: 14px;
        }
    }
</style>
