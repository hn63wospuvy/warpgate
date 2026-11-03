<script lang="ts">
    import {
        FileBadge,
        IdCard,
        KeyRound,
        Lock,
        Plus,
        Smartphone,
    } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import CertificateCredentialModal from 'admin/CertificateCredentialModal.svelte'
    import CredentialUsedStateBadge from 'common/CredentialUsedStateBadge.svelte'
    import Loadable from 'common/Loadable.svelte'
    import { showToast } from 'common/ui/toast'
    import {
        api,
        CredentialKind,
        type CredentialsState,
        type ExistingCertificateCredential,
        type ExistingOtpCredential,
        type ExistingPublicKeyCredential,
        PasswordState,
    } from 'gateway/lib/api'
    import { deleteCertificateKey } from 'gateway/lib/certificateStore'
    import { serverInfo } from 'gateway/lib/store'
    import OtpEnrollment from './profile/OtpEnrollment.svelte'
    import Panel from './profile/Panel.svelte'
    import PanelRow from './profile/PanelRow.svelte'
    import PasswordForm from './profile/PasswordForm.svelte'
    import PublicKeyForm from './profile/PublicKeyForm.svelte'

    let creds: CredentialsState | undefined = $state()

    let addingPublicKey = $state(false)
    let issuingCertificateCredential = $state(false)
    let addingOtp = $state(false)
    let changingPassword = $state(false)

    const initPromise = init()

    async function init() {
        creds = await api.getMyCredentials()
    }

    const otpEnforced = $derived($serverInfo?.otpSetupEnforced ?? false)

    function policyRequires(kind: CredentialKind): boolean {
        return Object.values(creds?.credentialPolicy ?? {}).some(l =>
            l?.includes(kind),
        )
    }

    async function changePassword(password: string) {
        if (!creds) {
            return
        }
        const state = await api.changeMyPassword({
            changePasswordRequest: { password },
        })
        creds.password = state
        changingPassword = false
        showToast('Password updated')
    }

    async function createPublicKey(label: string, opensshPublicKey: string) {
        if (!creds) {
            return
        }
        const credential = await api.addMyPublicKey({
            newPublicKeyCredential: {
                label,
                opensshPublicKey,
            },
        })
        creds.publicKeys.push(credential)
        addingPublicKey = false
        showToast('SSH key added')
    }

    async function deletePublicKey(credential: ExistingPublicKeyCredential) {
        if (!creds) {
            return
        }
        creds.publicKeys = creds.publicKeys.filter(c => c.id !== credential.id)
        await api.deleteMyPublicKey(credential)
    }

    async function createOtp(secretKey: number[]) {
        if (!creds) {
            return
        }
        const credential = await api.addMyOtp({
            newOtpCredential: {
                secretKey,
            },
        })
        creds.otp.push(credential)
        addingOtp = false
        showToast('Authenticator added')
    }

    async function deleteOtp(credential: ExistingOtpCredential) {
        if (!creds) {
            return
        }
        creds.otp = creds.otp.filter(c => c.id !== credential.id)
        await api.deleteMyOtp(credential)
    }

    async function issueCertificate(label: string, publicKeyPem: string) {
        const response = await api.issueMyCertificate({
            issueCertificateCredentialRequest: {
                label,
                publicKeyPem,
            },
        })
        if (creds) {
            creds.certificates.push(response.credential)
        }
        return response
    }

    async function deleteCertificate(
        credential: ExistingCertificateCredential,
    ) {
        if (!creds) {
            return
        }
        if (confirm('Permanently revoke certificate?')) {
            creds.certificates = creds.certificates.filter(
                c => c.id !== credential.id,
            )
            await api.revokeMyCertificate(credential)
            await deleteCertificateKey(credential.id)
        }
    }

    function passwordSubtitle(state: PasswordState): string {
        switch (state) {
            case PasswordState.Set:
                return 'Used to sign in to Warpgate and its targets'
            case PasswordState.MultipleSet:
                return 'Multiple passwords are set'
            default:
                return 'Your account has no password set'
        }
    }

    function passwordButton(state: PasswordState): string {
        switch (state) {
            case PasswordState.Set:
                return 'Change'
            case PasswordState.MultipleSet:
                return 'Reset password'
            default:
                return 'Set password'
        }
    }

    function dateAdded(date: Date | undefined): string {
        return date ? `added ${date.toLocaleDateString()}` : ''
    }
</script>

<Loadable promise={initPromise}>
    {#if creds}
        <Panel id="sign-in">
            <PanelRow
                header
                icon={Lock}
                title="Password"
                subtitle={passwordSubtitle(creds.password)}
            >
                {#snippet actions()}
                    <button
                        type="button"
                        class="btn btn-secondary"
                        onclick={() => (changingPassword = !changingPassword)}
                    >
                        {changingPassword
                            ? 'Cancel'
                            : passwordButton(
                                  creds?.password ?? PasswordState.Unset,
                              )}
                    </button>
                {/snippet}
                {#if changingPassword ||
                    (creds.password === PasswordState.Unset &&
                        policyRequires(CredentialKind.Password))}
                    <div class="stack">
                        {#if creds.password === PasswordState.Unset &&
                            policyRequires(CredentialKind.Password)}
                            <Alert color="warning" fade={false}>
                                Your credential policy requires using a password
                                for authentication. Without one, you won't be
                                able to log in.
                            </Alert>
                        {/if}
                        {#if changingPassword}
                            <PasswordForm
                                save={changePassword}
                                cancel={() => (changingPassword = false)}
                                submitLabel={creds.password ===
                                PasswordState.Unset
                                    ? 'Set password'
                                    : 'Update password'}
                            />
                        {/if}
                    </div>
                {/if}
            </PanelRow>

            <PanelRow
                header
                icon={Smartphone}
                title="Two-factor authentication"
                pill={creds.otp.length
                    ? { label: 'On', tone: 'on' }
                    : { label: 'Off', tone: 'off' }}
                subtitle={creds.otp.length
                    ? `Authenticator app · ${creds.otp.length} ${creds.otp.length === 1 ? 'device' : 'devices'}`
                    : 'Add an authenticator app as a second factor for logging in.'}
            >
                {#snippet actions()}
                    <button
                        type="button"
                        class="btn btn-secondary"
                        onclick={() => (addingOtp = !addingOtp)}
                    >
                        {#if addingOtp}
                            Cancel
                        {:else if creds?.otp.length}
                            <Plus size={14} />
                            Add device
                        {:else}
                            Set up
                        {/if}
                    </button>
                {/snippet}
                {#if addingOtp ||
                    otpEnforced ||
                    (creds.otp.length === 0 &&
                        policyRequires(CredentialKind.Totp))}
                    <div class="stack">
                        {#if creds.otp.length === 0 &&
                            policyRequires(CredentialKind.Totp)}
                            <Alert color="warning" fade={false}>
                                Your credential policy requires using a one-time
                                password for authentication. Without one, you
                                won't be able to log in.
                            </Alert>
                        {:else if otpEnforced && !addingOtp}
                            <div class="note">
                                One-time passwords are required on this server.
                            </div>
                        {/if}
                        {#if addingOtp && $serverInfo?.username}
                            <OtpEnrollment
                                username={$serverInfo.username}
                                confirm={createOtp}
                                cancel={() => (addingOtp = false)}
                            />
                        {/if}
                    </div>
                {/if}
            </PanelRow>

            {#each creds.otp as credential, index (credential.id)}
                {@const lastRequired = otpEnforced && creds.otp.length === 1}
                <PanelRow
                    icon={Smartphone}
                    title={creds.otp.length > 1
                        ? `Authenticator ${index + 1}`
                        : 'Authenticator app'}
                    subtitle="Time-based one-time passwords"
                >
                    {#snippet actions()}
                        <button
                            type="button"
                            class="btn btn-danger btn-sm"
                            disabled={lastRequired}
                            title={lastRequired
                                ? 'One-time passwords are required on this server - add another device first'
                                : ''}
                            onclick={() => deleteOtp(credential)}
                        >
                            Remove
                        </button>
                    {/snippet}
                </PanelRow>
            {/each}
        </Panel>

        <Panel id="ssh-keys">
            <PanelRow
                header
                title="SSH public keys"
                subtitle={creds.ldapLinked
                    ? 'Your SSH keys are loaded from LDAP.'
                    : 'Sign in to SSH targets without a password.'}
            >
                {#snippet actions()}
                    {#if !creds?.ldapLinked}
                        <button
                            type="button"
                            class="btn btn-secondary"
                            onclick={() => (addingPublicKey = !addingPublicKey)}
                        >
                            {#if addingPublicKey}
                                Cancel
                            {:else}
                                <Plus size={14} />
                                Add key
                            {/if}
                        </button>
                    {/if}
                {/snippet}
                {#if addingPublicKey ||
                    (creds.publicKeys.length === 0 &&
                        creds.credentialPolicy.ssh?.includes(
                            CredentialKind.PublicKey,
                        ))}
                    <div class="stack">
                        {#if creds.publicKeys.length === 0 &&
                            creds.credentialPolicy.ssh?.includes(
                                CredentialKind.PublicKey,
                            )}
                            <Alert color="warning" fade={false}>
                                Your credential policy requires using a public
                                key for authentication. Without one, you won't
                                be able to log in.
                            </Alert>
                        {/if}
                        {#if addingPublicKey}
                            <PublicKeyForm
                                save={createPublicKey}
                                cancel={() => (addingPublicKey = false)}
                            />
                        {/if}
                    </div>
                {/if}
            </PanelRow>
            {#each creds.publicKeys as credential (credential.id)}
                <PanelRow
                    icon={KeyRound}
                    title={credential.label}
                    subtitle={[
                        credential.abbreviated,
                        dateAdded(credential.dateAdded),
                    ]
                        .filter(Boolean)
                        .join(' · ')}
                    monoSubtitle
                >
                    {#snippet actions()}
                        <CredentialUsedStateBadge {credential} />
                        <button
                            type="button"
                            class="btn btn-danger btn-sm"
                            disabled={creds?.ldapLinked}
                            title={creds?.ldapLinked
                                ? 'SSH keys are managed by LDAP'
                                : ''}
                            onclick={() => deletePublicKey(credential)}
                        >
                            Remove
                        </button>
                    {/snippet}
                </PanelRow>
            {/each}
        </Panel>

        <Panel id="certificates">
            <PanelRow
                header
                title="Client certificates"
                subtitle="Connect to Kubernetes targets with a certificate."
            >
                {#snippet actions()}
                    <button
                        type="button"
                        class="btn btn-secondary"
                        onclick={() => (issuingCertificateCredential = true)}
                    >
                        <Plus size={14} />
                        Issue certificate
                    </button>
                {/snippet}
                {#if creds.certificates.length === 0 &&
                    creds.credentialPolicy.kubernetes?.includes(
                        CredentialKind.Certificate,
                    )}
                    <Alert color="warning" fade={false}>
                        Your credential policy requires using a certificate for
                        authentication. Without one, you won't be able to log
                        in.
                    </Alert>
                {/if}
            </PanelRow>
            {#each creds.certificates as credential (credential.id)}
                <PanelRow
                    icon={FileBadge}
                    title={credential.label}
                    subtitle={`SHA-256 ${credential.fingerprint}`}
                    monoSubtitle
                >
                    {#snippet actions()}
                        <CredentialUsedStateBadge {credential} />
                        <button
                            type="button"
                            class="btn btn-danger btn-sm"
                            onclick={() => deleteCertificate(credential)}
                        >
                            Revoke
                        </button>
                    {/snippet}
                </PanelRow>
            {/each}
        </Panel>

        {#if creds.sso.length > 0}
            <Panel id="sso">
                <PanelRow
                    header
                    title="Single sign-on"
                    subtitle="Identities linked to your account."
                />
                {#each creds.sso as credential (credential.id)}
                    <PanelRow
                        icon={IdCard}
                        title={credential.email}
                        subtitle={credential.provider}
                    />
                {/each}
            </Panel>
        {/if}
    {/if}
</Loadable>

{#if issuingCertificateCredential && $serverInfo?.username}
    <CertificateCredentialModal
        bind:isOpen={issuingCertificateCredential}
        save={issueCertificate}
        username={$serverInfo.username}
        onClose={() => {
            issuingCertificateCredential = false
        }}
    />
{/if}

<style lang="scss">
    .stack {
        display: flex;
        flex-direction: column;
        gap: 12px;

        :global(.alert) {
            margin: 0;
        }
    }

    .note {
        font-size: 13px;
        color: var(--wg-muted);
    }
</style>
