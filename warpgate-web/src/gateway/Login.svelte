<script lang="ts">
    import {
        Apple,
        ArrowLeft,
        Building2,
        KeyRound,
        Mail,
        Smartphone,
    } from '@lucide/svelte'
    import { Alert } from '@sveltestrap/sveltestrap'
    import { onControlPlane } from 'common/controlPlane'
    import { stringifyError } from 'common/errors'
    import { navigateToExternalUrl, routeQueryParams } from 'common/helpers'
    import Loadable from 'common/Loadable.svelte'

    import {
        ApiAuthState,
        api,
        LoginFailureResponseFromJSON,
        PasswordLoginMode,
        ResponseError,
        type SsoProviderDescription,
        SsoProviderKind,
    } from 'gateway/lib/api'
    import { reloadServerInfo, serverInfo } from 'gateway/lib/store'
    import AuthLayout from 'gateway/profile/AuthLayout.svelte'
    import { get } from 'svelte/store'
    import { replace } from 'svelte-spa-router'

    let error: string | null = $state(null)
    let username = $state('')
    let password = $state('')
    let otp = $state('')
    let busy = $state(false)
    let credentialRejected = $state(false)
    let otpInput: HTMLInputElement | undefined = $state()
    let authState: ApiAuthState | undefined = $state()
    let ssoProvidersPromise = api.getSsoProviders()
    let showPasswordLogin = $state(false)

    const passwordLoginMode = $derived(
        $serverInfo?.passwordLoginMode ?? PasswordLoginMode.Enabled,
    )
    const passwordLoginAllowed = $derived(
        passwordLoginMode !== PasswordLoginMode.Disabled,
    )
    const passwordLoginMinimized = $derived(
        passwordLoginMode === PasswordLoginMode.Minimized,
    )

    const urlParams = routeQueryParams()
    const nextURL = urlParams.get('next') ?? undefined
    const reauthRequired = urlParams.get('reauth') === '1'
    const serverErrorMessage = new URLSearchParams(location.search).get(
        'login_error',
    )
    const initPromise = init()

    const isFreshState = $derived(
        authState === ApiAuthState.NotStarted ||
            authState === ApiAuthState.Failed ||
            authState === ApiAuthState.IpRejected,
    )
    const canEnterPassword = $derived(
        (isFreshState || authState === ApiAuthState.PasswordNeeded) &&
            passwordLoginAllowed,
    )
    const showCredentialForm = $derived(
        canEnterPassword && (!passwordLoginMinimized || showPasswordLogin),
    )
    const showSso = $derived(
        isFreshState || authState === ApiAuthState.SsoNeeded,
    )

    function continueHint(state: ApiAuthState | undefined): string {
        switch (state) {
            case ApiAuthState.PasswordNeeded:
                return 'Enter your password to finish signing in.'
            case ApiAuthState.SsoNeeded:
                return 'Continue with your identity provider to finish signing in.'
            case ApiAuthState.WebUserApprovalNeeded:
                return 'This sign-in has to be approved from another session.'
            case ApiAuthState.PublicKeyNeeded:
                return 'This sign-in needs a public key, which the browser cannot provide.'
            case ApiAuthState.UserLocked:
                return 'This account is locked.'
            case ApiAuthState.IpBlocked:
                return 'Sign-in from your address is temporarily blocked.'
            default:
                return 'Finish the remaining steps to sign in.'
        }
    }

    async function init() {
        try {
            authState = (await api.getDefaultAuthState()).state
        } catch (err) {
            if (err instanceof ResponseError) {
                if (err.response.status === 404) {
                    authState = ApiAuthState.NotStarted
                }
            } else {
                throw err
            }
        }
        await continueWithState()
    }

    function sanitizeRedirect(url: string): string | undefined {
        try {
            const resolved = new URL(url, location.origin)
            return resolved.origin === location.origin
                ? resolved.href
                : undefined
        } catch {
            return undefined
        }
    }

    function success() {
        const next = nextURL ? sanitizeRedirect(nextURL) : undefined
        const target = onControlPlane(
            get(serverInfo),
            new URL(next ?? '/@warpgate#/', location.origin),
        )
        if (next || new URL(target).origin !== location.origin) {
            location.assign(target)
        } else {
            replace('/')
        }
    }

    async function continueWithState({ allowSsoRedirect = true } = {}) {
        if (authState === ApiAuthState.Success) {
            success()
        }
        if (authState === ApiAuthState.SsoNeeded && allowSsoRedirect) {
            const providers = await ssoProvidersPromise
            if (providers.length === 1) {
                // biome-ignore lint/style/noNonNullAssertion: length checked above
                startSSO(providers[0]!)
            }
        }
        if (authState === ApiAuthState.OtpNeeded) {
            setTimeout(() => {
                otpInput?.focus()
            })
        }
    }

    async function login() {
        busy = true
        try {
            await _login()
        } finally {
            busy = false
        }
    }

    async function _login() {
        error = null
        credentialRejected = false
        try {
            if (authState === ApiAuthState.OtpNeeded) {
                await api.otpLogin({
                    otpLoginRequest: {
                        otp,
                    },
                })
            } else {
                await api.login({
                    loginRequest: {
                        username,
                        password,
                    },
                })
            }
            await reloadServerInfo()
            success()
        } catch (err) {
            if (err instanceof ResponseError) {
                if (err.response.status === 401) {
                    const failure = LoginFailureResponseFromJSON(
                        await err.response.json(),
                    )
                    authState = failure.state
                    credentialRejected = failure.credentialRejected ?? false

                    // Don't auto-advance to another auth method (e.g. SSO) when
                    // the submitted credential was rejected — show the error and
                    // let the user retry or pick a method themselves.
                    continueWithState({ allowSsoRedirect: !credentialRejected })
                } else {
                    error = await err.response.text()
                }
            } else {
                error = await stringifyError(err)
            }
        }
    }

    async function cancel() {
        await api.cancelDefaultAuth()
        location.reload()
    }

    async function startSSO(provider: SsoProviderDescription) {
        busy = true
        try {
            const p = await api.startSso({ name: provider.name, next: nextURL })
            navigateToExternalUrl(p.url)
        } catch (err) {
            error = await stringifyError(err)
            busy = false
        }
    }
</script>

{#snippet localLoginForm()}
    <form
        class="stack"
        autocomplete="on"
        onsubmit={e => {
            login()
            e.preventDefault()
        }}
    >
        <label class="auth-field">
            Username
            <!-- svelte-ignore a11y_autofocus -->
            <input
                bind:value={username}
                name="username"
                autocomplete="username"
                disabled={busy}
                class="form-control auth-input"
                required
                autofocus
            >
        </label>

        <label class="auth-field">
            Password
            <input
                bind:value={password}
                name="password"
                type="password"
                autocomplete="current-password"
                placeholder="••••••••"
                disabled={busy}
                required
                class="form-control auth-input"
            >
        </label>

        <button
            class="btn btn-primary auth-submit"
            type="submit"
            disabled={busy}
        >
            Continue
        </button>
    </form>
{/snippet}

{#snippet separator()}
    <div class="separator" aria-hidden="true">or</div>
{/snippet}

<AuthLayout>
    <Loadable promise={initPromise}>
        <div class="login">
            {#if authState === ApiAuthState.OtpNeeded}
                <div class="auth-icon"><Smartphone size={22} /></div>
                <div class="auth-title">
                    <h1 class="otp-title">Two-factor check</h1>
                    <p>
                        Enter the code from your authenticator app
                        {#if username}
                            for <strong>{username}</strong>
                        {/if}
                    </p>
                </div>
                <form
                    class="stack"
                    onsubmit={e => {
                        login()
                        e.preventDefault()
                    }}
                >
                    <!-- svelte-ignore a11y_autofocus -->
                    <input
                        bind:value={otp}
                        bind:this={otpInput}
                        name="otp"
                        aria-label="One-time password"
                        required
                        pattern="\d&lbrace;6,8&rbrace;"
                        maxlength="8"
                        placeholder="000000"
                        autocomplete="one-time-code"
                        autofocus
                        inputmode="numeric"
                        disabled={busy}
                        class="form-control otp-input"
                    >
                    <button
                        class="btn btn-primary auth-submit"
                        type="submit"
                        disabled={busy}
                    >
                        Verify and sign in
                    </button>
                </form>
            {:else if isFreshState}
                <div class="auth-title">
                    <h1>Sign in</h1>
                    <p>
                        Access your servers, databases and internal apps through
                        one gateway.
                    </p>
                </div>
            {:else}
                <div class="auth-title">
                    <h1>Continue sign-in</h1>
                    <p>{continueHint(authState)}</p>
                </div>
            {/if}

            {#if showCredentialForm}
                {@render localLoginForm()}
            {/if}

            {#if reauthRequired}
                <Alert color="warning" fade={false}>
                    The security policy requires you to sign in again before
                    accessing this function.
                </Alert>
            {/if}
            {#if credentialRejected || authState === ApiAuthState.Failed}
                <Alert color="danger" fade={false}>Incorrect credentials</Alert>
            {/if}
            {#if authState === ApiAuthState.IpRejected}
                <Alert color="danger" fade={false}>
                    Login denied: your IP address is not in the allowed range
                    for this user
                </Alert>
            {/if}
            {#if serverErrorMessage}
                <Alert color="danger" fade={false}>{serverErrorMessage}</Alert>
            {/if}
            {#if error}
                <Alert color="danger" fade={false}>{error}</Alert>
            {/if}

            {#if showSso}
                <Loadable promise={ssoProvidersPromise}>
                    {#snippet children(ssoProviders)}
                        {#if ssoProviders.length}
                            {#if showCredentialForm}
                                {@render separator()}
                            {/if}
                            <div class="sso-buttons">
                                {#each ssoProviders as ssoProvider (ssoProvider.name)}
                                    <button
                                        type="button"
                                        class="btn btn-secondary auth-secondary"
                                        disabled={busy}
                                        onclick={() => startSSO(ssoProvider)}
                                    >
                                        {#if ssoProvider.kind ===
                                            SsoProviderKind.Google}
                                            <Mail size={16} />
                                        {:else if ssoProvider.kind ===
                                            SsoProviderKind.Apple}
                                            <Apple size={16} />
                                        {:else}
                                            <Building2 size={16} />
                                        {/if}
                                        {ssoProvider.label || ssoProvider.name}
                                    </button>
                                {/each}
                            </div>
                            {#if canEnterPassword &&
                                passwordLoginMinimized &&
                                !showPasswordLogin}
                                {@render separator()}
                            {/if}
                        {/if}
                    {/snippet}
                </Loadable>
            {/if}

            {#if canEnterPassword &&
                passwordLoginMinimized &&
                !showPasswordLogin}
                <button
                    type="button"
                    class="auth-link"
                    onclick={() => (showPasswordLogin = true)}
                >
                    <KeyRound size={14} />
                    Password login
                </button>
            {/if}

            {#if !isFreshState}
                {#if authState === ApiAuthState.OtpNeeded}
                    <button type="button" class="auth-link" onclick={cancel}>
                        <ArrowLeft size={14} />
                        Use a different account
                    </button>
                {:else}
                    <button
                        type="button"
                        class="btn btn-secondary auth-secondary"
                        onclick={cancel}
                    >
                        Cancel
                    </button>
                {/if}
            {/if}
        </div>
    </Loadable>
</AuthLayout>

<style lang="scss">
    .login {
        display: flex;
        flex-direction: column;
        gap: 18px;
    }

    .stack {
        display: flex;
        flex-direction: column;
        gap: 14px;
    }

    .otp-title {
        font-size: 22px !important;
    }

    .auth-title strong {
        color: var(--wg-text);
        font-weight: 600;
    }

    .otp-input {
        height: 56px;
        padding: 0 16px;
        border-radius: 12px;
        font: 500 26px var(--wg-mono);
        letter-spacing: 0.5em;
        text-indent: 0.5em;
        text-align: center;
    }

    .separator {
        display: flex;
        align-items: center;
        gap: 12px;
        color: var(--wg-muted);
        font-size: 12px;

        &::before,
        &::after {
            content: '';
            flex: 1;
            height: 1px;
            background: var(--wg-line-strong);
        }
    }

    .sso-buttons {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }
</style>
