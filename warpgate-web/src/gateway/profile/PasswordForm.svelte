<script lang="ts">
    import { stringifyError } from 'common/errors'
    import { PasswordPolicyViolation, ResponseError } from 'gateway/lib/api'

    interface Props {
        save: (password: string) => Promise<void>
        cancel: () => void
        submitLabel?: string
    }

    const { save, cancel, submitLabel = 'Update password' }: Props = $props()

    let password = $state('')
    let repeat = $state('')
    let busy = $state(false)
    let violations: PasswordPolicyViolation[] = $state([])
    let error: string | undefined = $state()
    let field: HTMLInputElement | undefined = $state()

    const mismatch = $derived(!!repeat && password !== repeat)

    $effect(() => {
        field?.focus()
    })

    const VIOLATION_TEXT: Record<PasswordPolicyViolation, string> = {
        [PasswordPolicyViolation.MissingDigit]: 'Must contain a digit',
        [PasswordPolicyViolation.MissingLowercase]:
            'Must contain a lowercase letter',
        [PasswordPolicyViolation.MissingUppercase]:
            'Must contain an uppercase letter',
        [PasswordPolicyViolation.MissingSpecial]:
            'Must contain a special character',
        [PasswordPolicyViolation.TooShort]: 'Must be longer',
    }

    async function submit(e: SubmitEvent) {
        e.preventDefault()
        if (!password || mismatch || busy) {
            return
        }
        busy = true
        error = undefined
        violations = []
        try {
            await save(password)
            password = ''
            repeat = ''
        } catch (err) {
            if (err instanceof ResponseError && err.response.status === 422) {
                violations = await err.response.json()
            } else {
                error = await stringifyError(err)
            }
        } finally {
            busy = false
        }
    }
</script>

<form class="password-form" onsubmit={submit}>
    <div class="fields">
        <input
            bind:this={field}
            bind:value={password}
            type="password"
            class="form-control"
            placeholder="New password"
            aria-label="New password"
            autocomplete="new-password"
            required
        >
        <input
            bind:value={repeat}
            type="password"
            class="form-control"
            class:is-invalid={mismatch}
            placeholder="Repeat new password"
            aria-label="Repeat new password"
            autocomplete="new-password"
            required
        >
        <button
            type="submit"
            class="btn btn-primary"
            disabled={busy || !password || password !== repeat}
        >
            {submitLabel}
        </button>
    </div>
    {#if mismatch}
        <div class="feedback">The passwords don't match.</div>
    {/if}
    {#if violations.length}
        <div class="feedback">
            Password must meet the following requirements:
            <ul>
                {#each violations as violation (violation)}
                    <li>{VIOLATION_TEXT[violation] ?? violation}</li>
                {/each}
            </ul>
        </div>
    {/if}
    {#if error}
        <div class="feedback">{error}</div>
    {/if}
    <button type="button" class="btn btn-ghost btn-sm cancel" onclick={cancel}>
        Cancel
    </button>
</form>

<style lang="scss">
    .password-form {
        display: flex;
        flex-direction: column;
        gap: 10px;
    }

    .fields {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
        gap: 12px;

        input,
        button {
            height: 40px;
        }
    }

    .feedback {
        color: var(--wg-danger);
        font-size: 13px;

        ul {
            margin: 4px 0 0;
            padding-left: 1.2rem;
        }
    }

    .cancel {
        align-self: flex-start;
    }
</style>
