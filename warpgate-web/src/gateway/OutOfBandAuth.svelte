<script lang="ts">
    import { ArrowLeft, Check, ShieldQuestion, X } from '@lucide/svelte'
    import {
        ButtonGroup,
        Dropdown,
        DropdownItem,
        DropdownMenu,
        DropdownToggle,
    } from '@sveltestrap/sveltestrap'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { formatDurationAsHumantime } from 'common/duration'
    import { errorStatus } from 'common/errors'
    import Loadable from 'common/Loadable.svelte'
    import RelativeDate from 'common/RelativeDate.svelte'
    import {
        ApiAuthState,
        ApprovalScope,
        type AuthStateResponseInternal,
        api,
    } from 'gateway/lib/api'
    import AuthLayout from 'gateway/profile/AuthLayout.svelte'

    interface Props {
        params: { stateId: string }
    }

    let { params }: Props = $props()

    let authState: AuthStateResponseInternal | undefined = $state()

    let cachingGrace = $derived(authState?.webApprovalCachingGraceSeconds ?? 0)
    let cachingEnabled = $derived(cachingGrace > 0)
    let graceLabel = $derived(formatDurationAsHumantime(cachingGrace))

    const initPromise = init()

    async function init() {
        try {
            authState = await api.getAuthState({ id: params.stateId })
        } catch (err) {
            // The link is printed by a client and followed later, in whatever
            // browser session the user happens to have — so landing on a
            // request that has finished, or on someone else's, is ordinary.
            if (errorStatus(err) === 404) {
                throw new Error(
                    'This request is no longer waiting. It may have been answered already, timed out, or belong to a different account than the one you are signed in as.',
                )
            }
            throw err
        }
    }

    // The endpoints return only whether the decision was recorded, and the
    // request is no longer pending afterwards, so re-reading it would 404 on
    // any node that isn't holding the login. `window.close()` is a courtesy —
    // a browser that refuses it for a page the user opened themselves leaves
    // this showing the outcome.
    function resolved(state: ApiAuthState) {
        if (authState) {
            authState = { ...authState, state }
        }
        window.close()
    }

    async function approve(scope: ApprovalScope) {
        await api.approveAuth({
            id: params.stateId,
            approveAuthRequest: { scope },
        })
        resolved(ApiAuthState.Success)
    }

    async function reject() {
        await api.rejectAuth({ id: params.stateId })
        resolved(ApiAuthState.Failed)
    }
</script>

<AuthLayout>
    <Loadable promise={initPromise}>
        {#if authState}
            <div class="auth-icon"><ShieldQuestion size={22} /></div>
            <div class="auth-title">
                <h1>Authorize {authState.protocol} session?</h1>
                <p>
                    Requested <RelativeDate date={authState.started} />
                    {#if authState.address}
                        from <span class="mono">{authState.address}</span>
                    {/if}
                </p>
            </div>

            <div class="key-block">
                <div class="key-label">
                    Make sure this security key matches your authentication
                    prompt
                </div>
                <div class="identification-string">
                    {#each authState?.identificationString as char, i (i)}
                        <span class="char">{char}</span>
                    {/each}
                </div>
            </div>

            {#if authState.state === ApiAuthState.Success}
                <div class="outcome ok"><Check size={16} /> Approved</div>
            {:else if authState.state === ApiAuthState.Failed}
                <div class="outcome denied"><X size={16} /> Rejected</div>
            {:else}
                <div class="actions">
                    {#if cachingEnabled}
                        <ButtonGroup class="approve-group">
                            <AsyncButton
                                color="primary"
                                class="flex-grow-1"
                                click={() => approve(ApprovalScope.Target)}
                            >
                                Authorize & remember for {graceLabel}
                            </AsyncButton>
                            <Dropdown class="btn-group">
                                <DropdownToggle
                                    color="primary"
                                    caret
                                    class="ps-2"
                                    aria-label="More approval options"
                                />
                                <DropdownMenu end>
                                    <DropdownItem
                                        onclick={() =>
                                            approve(ApprovalScope.AllTargets)}
                                    >
                                        Authorize for all targets & remember for
                                        {graceLabel}
                                    </DropdownItem>
                                    <DropdownItem
                                        onclick={() =>
                                            approve(ApprovalScope.Once)}
                                    >
                                        Authorize this time only
                                    </DropdownItem>
                                </DropdownMenu>
                            </Dropdown>
                        </ButtonGroup>
                    {:else}
                        <AsyncButton
                            color="primary"
                            class="auth-submit"
                            click={() => approve(ApprovalScope.Once)}
                        >
                            Authorize
                        </AsyncButton>
                    {/if}
                    <AsyncButton
                        color="secondary"
                        class="auth-secondary"
                        click={reject}
                    >
                        Reject
                    </AsyncButton>
                </div>
            {/if}
        {/if}
    </Loadable>
    <a class="auth-link" href="/@warpgate#/">
        <ArrowLeft size={14} />
        Back to targets
    </a>
</AuthLayout>

<style lang="scss">
    .mono {
        font-family: var(--wg-mono);
        color: var(--wg-text);
    }

    .key-block {
        display: flex;
        flex-direction: column;
        gap: 10px;
    }

    .key-label {
        font: 500 13px var(--wg-sans);
    }

    .identification-string {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
    }

    .char {
        min-width: 48px;
        height: 56px;
        padding: 0 10px;
        display: grid;
        place-items: center;
        border-radius: 12px;
        background: var(--wg-surface2);
        border: 1px solid var(--wg-line-strong);
        font: 600 28px var(--wg-mono);
    }

    .actions {
        display: flex;
        flex-direction: column;
        gap: 8px;

        :global(.approve-group) {
            display: flex;
            width: 100%;
        }

        :global(.approve-group .btn) {
            min-height: 44px;
        }
    }

    .outcome {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 12px 14px;
        border-radius: 10px;
        font: 600 14px var(--wg-sans);

        &.ok {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }

        &.denied {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }
</style>
