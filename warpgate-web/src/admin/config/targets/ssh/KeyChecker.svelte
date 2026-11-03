<script lang="ts">
    import { CircleAlert, CircleDashed, LoaderCircle } from '@lucide/svelte'
    import {
        api,
        type CheckSshHostKeyResponseBody,
        type SSHKnownHost,
        type TargetOptionsTargetSSHOptions,
    } from 'admin/lib/api'
    import AsyncButton from 'common/AsyncButton.svelte'
    import { stringifyError } from 'common/errors'
    import KeyCheckerResult, {
        type CheckResult,
        Key,
    } from './KeyCheckerResult.svelte'

    type State =
        | {
              state: 'initializing'
          }
        | {
              state: 'not-checked'
              hasTrustedKeys: boolean
          }
        | {
              state: 'checking'
              previousResult: CheckResult | null
          }
        | {
              state: 'ready'
              result: CheckResult
          }
        | {
              state: 'error'
              error: string
          }

    let _state: State = $state({
        state: 'initializing',
    })

    interface Props {
        id: string
        options: TargetOptionsTargetSSHOptions
    }

    let { id, options }: Props = $props()
    let knownHosts: SSHKnownHost[] | null = $state(null)
    let remoteHostKey: CheckSshHostKeyResponseBody | null = $state(null)

    $effect(() => {
        ;(async () => {
            options // run effect when options get reassigned after saving, since changes in host/ip invalidate the currenty loaded known hosts
            _state = { state: 'initializing' }
            await reloadKnownHosts()
            updateReadyState()
        })()
    })

    function updateReadyState() {
        if (!remoteHostKey) {
            if (knownHosts === null) {
                _state = { state: 'initializing' }
                return
            } else {
                _state = {
                    state: 'not-checked',
                    hasTrustedKeys: knownHosts.length > 0,
                }
                return
            }
        }

        _state = {
            state: 'ready',
            result: getCheckResult(knownHosts, remoteHostKey),
        }
    }

    function getCheckResult(
        knownHosts: SSHKnownHost[] | null,
        remoteHostKey: CheckSshHostKeyResponseBody,
    ): CheckResult {
        if (!remoteHostKey) throw new Error('Remote host key not loaded')

        const actualKey = new Key(
            remoteHostKey.remoteKeyType,
            remoteHostKey.remoteKeyBase64,
        )

        if (
            knownHosts?.some(
                k =>
                    k.keyType === remoteHostKey.remoteKeyType &&
                    k.keyBase64 === remoteHostKey.remoteKeyBase64,
            )
        ) {
            return {
                state: 'key-valid',
            }
        } else {
            return knownHosts?.length
                ? {
                      state: 'key-invalid',
                      actualKey,
                      trustedKeys: knownHosts.map(
                          k => new Key(k.keyType, k.keyBase64),
                      ),
                  }
                : {
                      state: 'key-unknown',
                      actualKey,
                  }
        }
    }

    async function reloadKnownHosts() {
        try {
            knownHosts = await api.getSshTargetKnownSshHostKeys({ id })
        } catch (err) {
            _state = { state: 'error', error: await stringifyError(err) }
            throw err
        }
    }

    /** Fetches the remote host key (connecting to the target) and compares it */
    export function check(): Promise<void> {
        return checkRemoteHostKey()
    }

    async function checkRemoteHostKey() {
        _state = {
            state: 'checking',
            previousResult: _state.state === 'ready' ? _state.result : null,
        }
        try {
            remoteHostKey = await api.checkSshHostKey({
                checkSshHostKeyRequest: { targetId: id },
            })
        } catch (err) {
            _state = { state: 'error', error: await stringifyError(err) }
            return
        }
        updateReadyState()
    }

    async function trustRemoteKey() {
        if (!remoteHostKey) return
        try {
            await api.addSshKnownHost({
                addSshKnownHostRequest: {
                    host: options.host,
                    port: options.port,
                    keyBase64: remoteHostKey.remoteKeyBase64,
                    keyType: remoteHostKey.remoteKeyType,
                },
            })
        } catch (err) {
            _state = { state: 'error', error: await stringifyError(err) }
            throw err
        }
        await reloadKnownHosts()
        updateReadyState()
    }
</script>

<div class="host-key-status">
    <div class="result">
        {#if _state.state === 'initializing'}
            <div class="line">
                <LoaderCircle size={16} class="spin" />
                Looking for trusted keys…
            </div>
        {/if}

        {#if _state.state === 'not-checked'}
            <div class="line">
                <CircleDashed size={16} />
                {#if _state.hasTrustedKeys}
                    There is a saved trusted key
                {:else}
                    There are no trusted host keys yet
                {/if}
            </div>
        {/if}

        {#if _state.state === 'checking'}
            {#if _state.previousResult}
                <KeyCheckerResult result={_state.previousResult} />
            {:else}
                <div class="line">
                    <LoaderCircle size={16} class="spin" />
                    Retrieving remote host key…
                </div>
            {/if}
        {/if}

        {#if _state.state === 'ready'}
            <KeyCheckerResult result={_state.result} />
        {/if}

        {#if _state.state === 'error'}
            <div class="line danger">
                <CircleAlert size={16} />
                <span class="error">{_state.error}</span>
            </div>
        {/if}
    </div>

    <div class="buttons">
        {#if _state.state === 'ready' && _state.result.state === 'key-unknown'}
            <AsyncButton color="primary" size="sm" click={trustRemoteKey}>
                Trust
            </AsyncButton>
        {/if}

        {#if _state.state === 'ready' && _state.result.state === 'key-invalid'}
            <AsyncButton color="danger" size="sm" click={trustRemoteKey}>
                Trust the new key
            </AsyncButton>
        {/if}

        <AsyncButton color="secondary" size="sm" click={checkRemoteHostKey}>
            {#if _state.state === 'ready' ||
                (_state.state === 'checking' && _state.previousResult)}
                Recheck
            {:else}
                Check host key
            {/if}
        </AsyncButton>
    </div>
</div>

<style lang="scss">
    .host-key-status {
        display: flex;
        flex-wrap: wrap;
        align-items: flex-start;
        gap: 10px 12px;
        padding: 12px 14px;
        background: var(--wg-surface2);
        border: 1px solid var(--wg-line);
        border-radius: var(--wg-radius);
    }

    .result {
        flex: 1 1 260px;
        min-width: 0;
    }

    .line {
        display: flex;
        align-items: center;
        gap: 8px;
        min-height: 30px;
        font: 500 13px var(--wg-sans);
        color: var(--wg-muted);

        :global(svg) {
            flex: none;
        }

        &.danger {
            color: var(--wg-danger);
        }
    }

    .error {
        min-width: 0;
        overflow-wrap: anywhere;
    }

    .buttons {
        display: flex;
        flex-wrap: wrap;
        gap: 8px;
        flex: none;
    }

    .line :global(.spin) {
        animation: kc-spin 1s linear infinite;
    }

    @keyframes kc-spin {
        to {
            transform: rotate(360deg);
        }
    }

    @media (prefers-reduced-motion: reduce) {
        .line :global(.spin) {
            animation: none;
        }
    }
</style>
