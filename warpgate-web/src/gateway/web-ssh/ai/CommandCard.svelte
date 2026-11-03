<script lang="ts">
    import {
        Ban,
        Check,
        ChevronRight,
        Clock,
        Copy,
        Keyboard,
        KeyRound,
        LoaderCircle,
        OctagonX,
        Play,
        SendHorizontal,
        ShieldAlert,
        SkipForward,
        TriangleAlert,
    } from '@lucide/svelte'
    import { showToast } from 'common/ui/toast'
    import type { CommandCard } from './agent.svelte'
    import { truncateOutput } from './context'
    import { revealHidden } from './risk'

    interface Props {
        card: CommandCard
        /** Another command or request is in progress */
        busy: boolean
        /** Auto mode is on (show why a card waits for approval) */
        auto: boolean
        onRun: () => void
        onSkip: () => void
        onConfirm: () => void
        onCancel: () => void
        /** Types an answer into the running command (followed by Enter) */
        onInput: (text: string) => void
        /** Sends Ctrl+C to the running command */
        onInterrupt: () => void
    }

    let {
        card,
        busy,
        auto,
        onRun,
        onSkip,
        onConfirm,
        onCancel,
        onInput,
        onInterrupt,
    }: Props = $props()

    // Answer for a running command's prompt. Never stored beyond this field:
    // it may be a password.
    let answer = $state('')
    let manualInput = $state(false)
    let answerField: HTMLInputElement | undefined = $state()
    const showInput = $derived(
        card.status === 'running' && (!!card.input || manualInput),
    )
    const secret = $derived(!!card.input?.secret)

    $effect(() => {
        if (card.status !== 'running') {
            answer = ''
            manualInput = false
        }
    })

    $effect(() => {
        // a fresh prompt (not a yes/no one) takes the focus
        if (card.input && !card.input.confirm) {
            queueMicrotask(() => answerField?.focus())
        }
    })

    function sendAnswer(text = answer) {
        onInput(text)
        answer = ''
        manualInput = false
    }

    // Exactly what would be typed; a command with hidden characters is shown
    // escaped and is never sent
    const shownCommand = $derived(
        card.hidden ? revealHidden(card.command) : card.command,
    )

    let el: HTMLDivElement | undefined = $state()

    // Bring the confirm step (or a start error) into view. Only the
    // conversation list scrolls: scrollIntoView() would also shift the
    // overflow-hidden terminal layout around it.
    function reveal() {
        const scroller = el?.closest<HTMLElement>('[data-ai-scroll]')
        if (!el || !scroller) {
            return
        }
        const box = el.getBoundingClientRect()
        const view = scroller.getBoundingClientRect()
        if (box.bottom > view.bottom) {
            scroller.scrollBy({
                top: Math.min(box.bottom - view.bottom + 8, box.top - view.top),
                behavior: 'smooth',
            })
        } else if (box.top < view.top) {
            scroller.scrollBy({
                top: box.top - view.top - 8,
                behavior: 'smooth',
            })
        }
    }

    $effect(() => {
        if (card.status === 'confirm' || card.error) {
            requestAnimationFrame(reveal)
        }
    })

    const shownOutput = $derived(card.output ? truncateOutput(card.output) : '')

    const statusLabel = $derived.by(() => {
        switch (card.status) {
            case 'running':
                return 'Running…'
            case 'completed':
                return card.interactive ? 'Sent to terminal' : 'Completed'
            case 'timeout':
                return 'Timed out'
            case 'stopped':
                return 'Stopped'
            case 'skipped':
                return 'Skipped'
            case 'rejected':
                return 'Cancelled'
            default:
                return ''
        }
    })

    function seconds(ms: number | undefined): string {
        if (ms === undefined) {
            return ''
        }
        return ms < 10_000
            ? `${(ms / 1000).toFixed(1)}s`
            : `${Math.round(ms / 1000)}s`
    }

    function lineCount(text: string): string {
        const n = text.split('\n').length
        return `${n} line${n === 1 ? '' : 's'}`
    }

    async function copy() {
        try {
            await navigator.clipboard.writeText(shownCommand)
            showToast('Command copied')
        } catch {
            showToast('Could not copy')
        }
    }
</script>

<div
    bind:this={el}
    class="card-cmd risk-{card.risk}"
    class:confirming={card.status === 'confirm'}
    class:muted={card.status === 'skipped' || card.status === 'rejected'}
>
    <div class="meta">
        <span class="risk">{card.risk}</span>
        {#if card.interactive}
            <span class="tag"><Keyboard size={11} />interactive</span>
        {/if}
        {#if card.risk !== card.serverRisk}
            <span
                class="escalated"
                title="The assistant rated this {card.serverRisk}; a client-side check raised it to {card.risk}."
                >raised</span
            >
        {/if}
        <span class="grow"></span>
        {#if statusLabel}
            <span class="status status-{card.status}">
                {#if card.status === 'running'}
                    <LoaderCircle size={12} class="spin" />
                {:else if card.status === 'completed'}
                    <Check size={12} />
                {:else if card.status === 'timeout'}
                    <Clock size={12} />
                {:else if card.status === 'rejected' ||
                    card.status === 'stopped'}
                    <Ban size={12} />
                {/if}
                {statusLabel}
                {#if card.durationMs !== undefined && card.status !== 'skipped'}
                    <span class="dur">{seconds(card.durationMs)}</span>
                {/if}
            </span>
        {/if}
    </div>

    <div class="cmd-row">
        <code class="cmd">{shownCommand}</code>
        <button
            type="button"
            class="copy"
            aria-label="Copy command"
            title="Copy"
            onclick={copy}
        >
            <Copy size={13} />
        </button>
    </div>

    {#if card.explanation}
        <div class="explain">{card.explanation}</div>
    {/if}

    {#if auto &&
        card.autoBlock &&
        (card.status === 'pending' || card.status === 'confirm')}
        <div class="approval">
            <ShieldAlert size={12} />Needs approval: {card.autoBlock}
        </div>
    {/if}

    {#if card.error}
        <div class="error" role="alert">
            <TriangleAlert size={13} />{card.error}
        </div>
    {/if}

    {#if card.status === 'confirm'}
        <div class="confirm" role="alertdialog" aria-label="Confirm command">
            <span class="q"
                ><TriangleAlert size={14} />Run destructive command?</span
            >
            <span class="grow"></span>
            <button type="button" class="btn-ghost-sm" onclick={onCancel}>
                Cancel
            </button>
            <button
                type="button"
                class="btn-danger-sm"
                disabled={busy}
                onclick={onConfirm}
            >
                Run anyway
            </button>
        </div>
    {:else if card.status === 'running'}
        {#if showInput}
            <form
                class="input-req"
                aria-label="Input for the running command"
                onsubmit={e => {
                    e.preventDefault()
                    sendAnswer()
                }}
            >
                <div class="input-prompt">
                    {#if secret}
                        <KeyRound size={13} />
                    {:else}
                        <Keyboard size={13} />
                    {/if}
                    <span class="mono"
                        >{card.input?.prompt ||
                            'Send input to the running command'}</span
                    >
                </div>
                {#if card.input?.confirm}
                    <div class="input-actions">
                        <button
                            type="button"
                            class="btn-run"
                            onclick={() => sendAnswer('y')}
                        >
                            Yes
                        </button>
                        <button
                            type="button"
                            class="btn-ghost-sm"
                            onclick={() => sendAnswer('n')}
                        >
                            No
                        </button>
                    </div>
                {/if}
                <div class="input-row">
                    <input
                        bind:this={answerField}
                        bind:value={answer}
                        class="mono"
                        type={secret ? 'password' : 'text'}
                        autocomplete={secret ? 'new-password' : 'off'}
                        autocapitalize="off"
                        spellcheck="false"
                        placeholder={secret
                            ? 'Password (not shown to the AI)'
                            : 'Type an answer, Enter to send'}
                        aria-label={card.input?.prompt || 'Input'}
                    >
                    <button
                        type="submit"
                        class="btn-run"
                        aria-label="Send input"
                    >
                        <SendHorizontal size={13} />
                    </button>
                </div>
                <div class="input-foot">
                    {#if secret}
                        <span
                            >Typed into the shell only; never stored or sent to
                            the AI.</span
                        >
                    {:else}
                        <span>Sent to the command as typed, then Enter.</span>
                    {/if}
                    <button
                        type="button"
                        class="btn-ghost-sm"
                        onclick={onInterrupt}
                        title="Send Ctrl+C"
                    >
                        <OctagonX size={12} />Ctrl+C
                    </button>
                </div>
            </form>
        {:else}
            <div class="actions">
                <button
                    type="button"
                    class="btn-ghost-sm"
                    onclick={() => (manualInput = true)}
                >
                    <Keyboard size={12} />Send input
                </button>
                <button
                    type="button"
                    class="btn-ghost-sm"
                    onclick={onInterrupt}
                    title="Send Ctrl+C"
                >
                    <OctagonX size={12} />Ctrl+C
                </button>
            </div>
        {/if}
    {:else if card.status === 'pending'}
        <div class="actions">
            {#if !card.hidden}
                <button
                    type="button"
                    class="btn-run"
                    class:danger={card.risk === 'destructive'}
                    disabled={busy}
                    onclick={onRun}
                >
                    <Play size={12} />Run
                </button>
            {/if}
            <button type="button" class="btn-ghost-sm" onclick={onSkip}>
                <SkipForward size={12} />Skip
            </button>
        </div>
    {/if}

    {#if card.note}
        <div class="note">{card.note}</div>
    {/if}

    {#if card.status === 'completed' ||
        card.status === 'timeout' ||
        card.status === 'stopped'}
        {#if !card.interactive}
            <details class="output">
                <summary>
                    <ChevronRight size={12} class="chev" />
                    {shownOutput
                        ? `Output · ${lineCount(shownOutput)}`
                        : 'No output'}
                </summary>
                {#if shownOutput}
                    <pre>{shownOutput}</pre>
                {/if}
            </details>
        {/if}
    {/if}
</div>

<style lang="scss">
    .card-cmd {
        --risk: var(--wg-ok);
        border: 1px solid var(--wg-line);
        border-radius: 10px;
        background: var(--wg-bg);
        padding: 9px 10px;
        display: flex;
        flex-direction: column;
        gap: 6px;
        min-width: 0;

        &.risk-caution {
            --risk: var(--wg-warn);
        }

        &.risk-destructive {
            --risk: var(--wg-danger);
        }

        &.confirming {
            border-color: var(--wg-danger);
            box-shadow: 0 0 0 1px var(--wg-danger);
        }

        &.muted {
            opacity: 0.6;
        }
    }

    .grow {
        flex: 1;
    }

    .meta {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px;
        font: 500 11px var(--wg-sans);
    }

    .risk {
        padding: 1px 7px;
        border-radius: 99px;
        text-transform: uppercase;
        letter-spacing: 0.04em;
        font-size: 10px;
        font-weight: 600;
        color: var(--risk);
        background: color-mix(in oklch, var(--risk) 14%, transparent);
    }

    .tag,
    .escalated {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        padding: 1px 7px;
        border-radius: 99px;
        border: 1px solid var(--wg-line-strong);
        color: var(--wg-muted);
        font-size: 10.5px;
    }

    .escalated {
        cursor: help;
    }

    .status {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        color: var(--wg-muted);

        &.status-completed {
            color: var(--wg-ok);
        }

        &.status-timeout,
        &.status-stopped {
            color: var(--wg-warn);
        }

        &.status-rejected {
            color: var(--wg-danger);
        }

        .dur {
            font-family: var(--wg-mono);
            color: var(--wg-muted);
        }

        :global(.spin) {
            animation: ai-spin 1s linear infinite;
        }
    }

    @keyframes ai-spin {
        to {
            transform: rotate(360deg);
        }
    }

    .cmd-row {
        display: flex;
        align-items: flex-start;
        gap: 6px;
        border-left: 3px solid var(--risk);
        border-radius: 6px;
        background: var(--wg-surface2);
        padding: 7px 6px 7px 9px;
    }

    .cmd {
        flex: 1;
        min-width: 0;
        font: 500 12.5px/1.5 var(--wg-mono);
        color: var(--wg-text);
        white-space: pre-wrap;
        word-break: break-word;
        background: none;
        padding: 0;
    }

    .copy {
        flex: none;
        display: grid;
        place-items: center;
        width: 22px;
        height: 22px;
        border: 0;
        border-radius: 5px;
        background: transparent;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover {
            color: var(--wg-text);
            background: var(--wg-line);
        }
    }

    .explain {
        font-size: 12.5px;
        line-height: 1.45;
        color: var(--wg-muted);
    }

    .error {
        display: flex;
        align-items: flex-start;
        gap: 6px;
        font-size: 12px;
        line-height: 1.4;
        color: var(--wg-danger);

        :global(svg) {
            flex: none;
            margin-top: 2px;
        }
    }

    .approval {
        display: inline-flex;
        align-items: center;
        align-self: flex-start;
        gap: 5px;
        padding: 2px 8px;
        border-radius: 6px;
        background: var(--wg-warn-soft);
        color: var(--wg-warn);
        font: 500 11.5px var(--wg-sans);
    }

    .note {
        font-size: 11.5px;
        color: var(--wg-muted);
        font-style: italic;
    }

    .actions,
    .confirm {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px;
    }

    .confirm {
        padding: 7px 8px;
        border-radius: 8px;
        background: var(--wg-danger-soft);

        .q {
            flex: 1 1 100%;
            display: inline-flex;
            align-items: center;
            gap: 6px;
            font: 600 12.5px var(--wg-sans);
            color: var(--wg-danger);
        }
    }

    button {
        font-family: var(--wg-sans);
    }

    .input-req {
        display: flex;
        flex-direction: column;
        gap: 7px;
        padding: 9px;
        border-radius: 8px;
        background: var(--wg-warn-soft);
        border: 1px solid color-mix(in oklch, var(--wg-warn) 35%, transparent);
    }

    .input-prompt {
        display: flex;
        align-items: flex-start;
        gap: 6px;
        color: var(--wg-warn);
        font: 600 12.5px var(--wg-sans);

        :global(svg) {
            flex: none;
            margin-top: 2px;
        }

        .mono {
            font: 500 12.5px var(--wg-mono);
            color: var(--wg-text);
            overflow-wrap: anywhere;
        }
    }

    .input-actions {
        display: flex;
        gap: 6px;
    }

    .input-row {
        display: flex;
        gap: 6px;

        input {
            flex: 1;
            min-width: 0;
            height: 34px;
            padding: 0 10px;
            border-radius: 7px;
            border: 1px solid var(--wg-line-strong);
            background: var(--wg-surface);
            color: var(--wg-text);
            font: 400 13px var(--wg-mono);
            outline: none;

            &:focus {
                border-color: var(--wg-accent);
                box-shadow: 0 0 0 3px var(--wg-accent-soft);
            }
        }

        .btn-run {
            height: 34px;
        }
    }

    .input-foot {
        display: flex;
        align-items: center;
        gap: 8px;
        font: 400 11.5px var(--wg-sans);
        color: var(--wg-muted);

        span {
            flex: 1;
            min-width: 0;
        }
    }

    .btn-run,
    .btn-ghost-sm,
    .btn-danger-sm {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        height: 28px;
        padding: 0 11px;
        border-radius: 7px;
        font-size: 12.5px;
        font-weight: 500;
        cursor: pointer;

        &:disabled {
            opacity: 0.5;
            cursor: not-allowed;
        }
    }

    .btn-run {
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);

        &:hover:not(:disabled) {
            background: var(--wg-accent-strong);
        }

        &.danger {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }

    .btn-ghost-sm {
        border: 1px solid var(--wg-line-strong);
        background: transparent;
        color: var(--wg-text);

        &:hover {
            background: var(--wg-surface2);
        }
    }

    .btn-danger-sm {
        border: 0;
        background: var(--wg-danger);
        color: #fff;

        &:hover:not(:disabled) {
            filter: brightness(1.08);
        }
    }

    .output {
        font-size: 12px;

        summary {
            display: inline-flex;
            align-items: center;
            gap: 4px;
            list-style: none;
            cursor: pointer;
            color: var(--wg-muted);
            user-select: none;

            &::-webkit-details-marker {
                display: none;
            }

            &:hover {
                color: var(--wg-text);
            }

            :global(.chev) {
                transition: transform 0.15s;
            }
        }

        &[open] summary :global(.chev) {
            transform: rotate(90deg);
        }

        pre {
            margin: 6px 0 0;
            max-height: 260px;
            overflow: auto;
            padding: 8px 10px;
            border-radius: 6px;
            background: var(--wg-term-bg);
            color: var(--wg-term-fg);
            font: 400 11.5px/1.45 var(--wg-mono);
            white-space: pre;
        }
    }
</style>
