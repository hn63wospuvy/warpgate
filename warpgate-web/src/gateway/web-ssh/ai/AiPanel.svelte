<script lang="ts">
    import {
        ArrowUp,
        Info,
        LoaderCircle,
        Play,
        Sparkles,
        Square,
        SquarePen,
        TriangleAlert,
        X,
    } from '@lucide/svelte'
    import type { AiAvailability, AiModelInfo } from 'gateway/lib/ai'
    import { tick, untrack } from 'svelte'
    import { SvelteMap } from 'svelte/reactivity'
    import {
        AiAgent,
        type AssistantEntry,
        MAX_AUTO_ROUNDS,
    } from './agent.svelte'
    import CommandCard from './CommandCard.svelte'
    import type { TerminalAccess } from './runner'

    interface Props {
        availability: AiAvailability
        sessionId: string
        targetName: string | null
        /** The shell tab on screen; each tab has its own conversation */
        shellId: string | null
        /** Name of that tab, e.g. "Shell 2" */
        shellLabel: string | null
        /** Open shell tabs (conversations of closed tabs are dropped) */
        shellIds: string[]
        /** A tab's shell, where its conversation runs commands */
        getTerminal: (
            shellId: string,
        ) => { access: TerminalAccess; cwd: string | null } | null
        /** Shell connected and writable */
        connected: boolean
        /** Panel is on screen (focus the input when it appears) */
        visible: boolean
        closable: boolean
        onClose: () => void
    }

    let {
        availability,
        sessionId,
        targetName,
        shellId,
        shellLabel,
        shellIds,
        getTerminal,
        connected,
        visible,
        closable,
        onClose,
    }: Props = $props()

    // --- model & auto preferences ---------------------------------------
    const MODEL_KEY = 'warpgateAiModel'
    const AUTO_KEY = 'warpgateAiAuto'
    const modelKey = (m: AiModelInfo) => `${m.provider_id}/${m.model}`

    function readStorage(key: string): string | null {
        try {
            return localStorage.getItem(key)
        } catch {
            return null
        }
    }
    function writeStorage(key: string, value: string) {
        try {
            localStorage.setItem(key, value)
        } catch {
            // ignore
        }
    }

    let selectedKey = $state(readStorage(MODEL_KEY) ?? '')
    const model = $derived(
        availability.models.find(m => modelKey(m) === selectedKey) ??
            availability.models[0] ??
            null,
    )
    let autoPref = $state(readStorage(AUTO_KEY) === '1')
    const auto = $derived(availability.allow_auto_run && autoPref)

    function selectModel(key: string) {
        selectedKey = key
        writeStorage(MODEL_KEY, key)
    }

    function toggleAuto() {
        autoPref = !autoPref
        writeStorage(AUTO_KEY, autoPref ? '1' : '0')
    }

    // Group the picker by provider when there are several
    const providers = $derived.by(() => {
        const groups: { id: string; name: string; models: AiModelInfo[] }[] = []
        for (const m of availability.models) {
            let g = groups.find(x => x.id === m.provider_id)
            if (!g) {
                g = { id: m.provider_id, name: m.provider_name, models: [] }
                groups.push(g)
            }
            g.models.push(m)
        }
        return groups
    })

    // --- agents: one conversation per shell tab ------------------------------
    // A conversation always runs its commands in the tab it was started in,
    // even while another tab is on screen.
    function makeAgent(id: string | null) {
        return new AiAgent({
            sessionId: () => sessionId,
            model: () => model,
            auto: () => auto,
            sendOutput: () => availability.send_terminal_output,
            targetName: () => targetName,
            terminal: () => (id ? getTerminal(id) : null),
        })
    }

    const agents = new SvelteMap<string, AiAgent>()
    // Shown while no tab is open; it has no shell to run anything in
    const noShell = makeAgent(null)

    $effect.pre(() => {
        const id = shellId
        untrack(() => {
            if (id && !agents.has(id)) {
                agents.set(id, makeAgent(id))
            }
        })
    })

    $effect(() => {
        const open = new Set(shellIds)
        untrack(() => {
            for (const [id, a] of agents) {
                if (!open.has(id)) {
                    a.stop()
                    agents.delete(id)
                }
            }
        })
    })

    const agent = $derived((shellId && agents.get(shellId)) || noShell)

    let input = $state('')
    let inputEl: HTMLTextAreaElement | undefined = $state()
    let scroller: HTMLDivElement | undefined = $state()

    const canSend = $derived(
        !!model && connected && !!shellId && !agent.busy && !!input.trim(),
    )

    function send() {
        if (!canSend) {
            return
        }
        agent.ask(input)
        input = ''
        autosize()
    }

    function onKeydown(e: KeyboardEvent) {
        if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
            e.preventDefault()
            send()
        }
    }

    function autosize() {
        tick().then(() => {
            if (!inputEl) {
                return
            }
            inputEl.style.height = 'auto'
            inputEl.style.height = `${Math.min(inputEl.scrollHeight, 140)}px`
        })
    }

    function newConversation() {
        agent.reset()
        input = ''
        autosize()
        inputEl?.focus({ preventScroll: true })
    }

    function useExample(text: string) {
        input = text
        autosize()
        inputEl?.focus({ preventScroll: true })
    }

    // keep the newest message in view
    let stickToBottom = true
    function onScroll() {
        if (!scroller) {
            return
        }
        stickToBottom =
            scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight <
            60
    }

    $effect(() => {
        // another tab's conversation: start at its newest message
        void agent
        stickToBottom = true
    })

    $effect(() => {
        // track everything that changes the conversation's height
        JSON.stringify(agent.entries)
        void agent.phase
        if (stickToBottom) {
            tick().then(() => {
                scroller?.scrollTo({ top: scroller.scrollHeight })
            })
        }
    })

    let wasVisible = false
    $effect(() => {
        if (visible && !wasVisible) {
            // no auto-focus on touch screens (it would pop up the keyboard)
            if (window.matchMedia('(pointer: fine)').matches) {
                requestAnimationFrame(() =>
                    inputEl?.focus({ preventScroll: true }),
                )
            }
        }
        wasVisible = visible
    })

    const pendingCount = (entry: AssistantEntry) =>
        entry.cards.filter(c => c.status === 'pending').length

    const isLastAssistant = (entry: AssistantEntry) => {
        for (let i = agent.entries.length - 1; i >= 0; i--) {
            const e = agent.entries[i]
            if (e?.kind === 'assistant') {
                return e.id === entry.id
            }
        }
        return false
    }

    const examples = [
        'Why is the disk almost full?',
        'Is nginx running? Show its recent errors',
        'What is using the most memory?',
    ]

    const statusText = $derived(
        agent.phase === 'thinking'
            ? 'Thinking…'
            : agent.phase === 'running'
              ? 'Running in the terminal…'
              : '',
    )

    export function stop() {
        for (const a of agents.values()) {
            a.stop()
        }
    }
</script>

<section class="ai" aria-label="AI assistant">
    <div class="head">
        <div class="title">
            <Sparkles size={16} />AI assistant
            {#if shellLabel}
                <span class="shell" title="Commands run in this tab"
                    >· {shellLabel}</span
                >
            {/if}
        </div>
        <button
            type="button"
            class="icon-btn"
            aria-label="New conversation"
            title="New conversation"
            disabled={!agent.entries.length && !agent.busy}
            onclick={newConversation}
        >
            <SquarePen size={15} />
        </button>
        {#if closable}
            <button
                type="button"
                class="icon-btn"
                aria-label="Close AI assistant"
                onclick={onClose}
            >
                <X size={16} />
            </button>
        {/if}
    </div>

    <div class="controls">
        <label class="model">
            <span class="visually-hidden">Model</span>
            <select
                value={model ? modelKey(model) : ''}
                onchange={e => selectModel(e.currentTarget.value)}
                title="Model"
            >
                {#if providers.length > 1}
                    {#each providers as p (p.id)}
                        <optgroup label={p.name}>
                            {#each p.models as m (modelKey(m))}
                                <option value={modelKey(m)}>
                                    {p.name}
                                    · {m.model}
                                </option>
                            {/each}
                        </optgroup>
                    {/each}
                {:else}
                    {#each availability.models as m (modelKey(m))}
                        <option value={modelKey(m)}>
                            {m.provider_name}
                            · {m.model}
                        </option>
                    {/each}
                {/if}
            </select>
        </label>
        {#if availability.allow_auto_run}
            <button
                type="button"
                class="auto"
                role="switch"
                aria-checked={autoPref}
                title="Runs read-only/safe single commands automatically; anything else asks"
                onclick={toggleAuto}
            >
                Auto
                <span class="track" class:on={autoPref}
                    ><span class="knob"></span></span
                >
            </button>
        {/if}
    </div>
    {#if auto}
        <div class="auto-note">
            <Info size={13} />
            <span
                >Auto runs read-only/safe single commands automatically;
                anything else asks.</span
            >
        </div>
    {/if}

    <div class="convo" data-ai-scroll bind:this={scroller} onscroll={onScroll}>
        {#if !agent.entries.length}
            <div class="empty">
                <div class="empty-icon"><Sparkles size={22} /></div>
                <div class="empty-title">
                    Ask for help with {targetName ?? 'this shell'}
                </div>
                <p>
                    The assistant suggests shell commands and explains them.
                    {auto
                        ? 'In Auto mode, read-only single commands run by themselves; anything else asks.'
                        : 'Nothing runs until you click Run.'}
                </p>
                <div class="examples">
                    {#each examples as ex (ex)}
                        <button
                            type="button"
                            class="example"
                            onclick={() => useExample(ex)}
                        >
                            {ex}
                        </button>
                    {/each}
                </div>
                {#if !availability.send_terminal_output}
                    <p class="small">
                        Terminal output is not shared with the AI (admin
                        setting).
                    </p>
                {/if}
            </div>
        {/if}

        {#each agent.entries as entry (entry.id)}
            {#if entry.kind === 'user'}
                <div class="user"><div class="bubble">{entry.text}</div></div>
            {:else if entry.kind === 'notice'}
                <div class="notice" class:error={entry.tone === 'error'}>
                    {#if entry.tone === 'error'}
                        <TriangleAlert size={13} />
                    {/if}
                    <span>{entry.text}</span>
                    {#if entry.retry && !agent.busy}
                        <button
                            type="button"
                            class="link-btn"
                            onclick={() => agent.retry()}
                        >
                            Retry
                        </button>
                    {/if}
                </div>
            {:else}
                {@const last = isLastAssistant(entry)}
                <div class="assistant">
                    <div class="avatar"><Sparkles size={13} /></div>
                    <div class="a-body">
                        {#if entry.text}
                            <div class="a-text">{entry.text}</div>
                        {/if}
                        {#if entry.done}
                            <div class="done-pill">Goal reached</div>
                        {/if}
                        {#if entry.cards.length}
                            <div class="cards">
                                {#each entry.cards as card (card.id)}
                                    <CommandCard
                                        {card}
                                        busy={agent.busy || !connected}
                                        {auto}
                                        onRun={() => agent.run(entry, card)}
                                        onSkip={() => agent.skip(entry, card)}
                                        onConfirm={() =>
                                            agent.confirm(entry, card)}
                                        onCancel={() =>
                                            agent.reject(entry, card)}
                                        onInput={text =>
                                            agent.provideInput(card, text)}
                                        onInterrupt={() =>
                                            agent.interrupt(card)}
                                    />
                                {/each}
                            </div>
                            {#if entry.autoPause && pendingCount(entry) && last}
                                <div class="pause">
                                    {#if entry.autoPause === 'approval'}
                                        Auto mode paused: this step includes a
                                        command that needs your approval.
                                    {:else if entry.autoPause === 'hold'}
                                        Auto mode paused because a command
                                        didn't finish. Review and run manually.
                                    {:else}
                                        Auto mode ran {MAX_AUTO_ROUNDS} rounds
                                        in a row. Continue?
                                        <button
                                            type="button"
                                            class="link-btn"
                                            disabled={agent.busy}
                                            onclick={() =>
                                                agent.continueAuto(entry)}
                                        >
                                            Continue
                                        </button>
                                    {/if}
                                </div>
                            {/if}
                            {#if pendingCount(entry) > 1}
                                <div class="run-all">
                                    <button
                                        type="button"
                                        class="btn-run-all"
                                        disabled={agent.busy || !connected}
                                        onclick={() => agent.runAll(entry)}
                                    >
                                        <Play size={12} />Run all ({pendingCount(
                                            entry,
                                        )})
                                    </button>
                                </div>
                            {/if}
                        {/if}
                    </div>
                </div>
            {/if}
        {/each}

        {#if statusText}
            <div class="working" role="status">
                <LoaderCircle size={14} class="spin" />
                <span>{statusText}</span>
                {#if agent.runningCommand && agent.phase === 'running'}
                    <code>{agent.runningCommand}</code>
                {/if}
            </div>
        {/if}
    </div>

    <div class="composer">
        {#if !connected}
            <div class="composer-note">
                The shell is not connected. Commands can't run right now.
            </div>
        {/if}
        <div class="input-wrap">
            <textarea
                bind:this={inputEl}
                bind:value={input}
                rows="1"
                placeholder={model
                    ? `Ask about ${targetName ?? 'this shell'}…`
                    : 'No AI model available'}
                title="Enter to send, Shift+Enter for a new line"
                disabled={!model}
                maxlength={4000}
                oninput={autosize}
                onkeydown={onKeydown}
                aria-label="Message to the AI assistant"
            ></textarea>
            {#if agent.busy}
                <button
                    type="button"
                    class="send stop"
                    aria-label="Stop"
                    title="Stop"
                    onclick={() => agent.stop()}
                >
                    <Square size={13} fill="currentColor" />
                </button>
            {:else}
                <button
                    type="button"
                    class="send"
                    aria-label="Send"
                    title="Send (Enter)"
                    disabled={!canSend}
                    onclick={send}
                >
                    <ArrowUp size={16} />
                </button>
            {/if}
        </div>
    </div>
</section>

<style lang="scss">
    .ai {
        position: relative;
        display: flex;
        flex-direction: column;
        flex: 1;
        min-height: 0;
        min-width: 300px;
        height: 100%;
        background: var(--wg-surface);
        color: var(--wg-text);
        font-family: var(--wg-sans);
    }

    button {
        font-family: var(--wg-sans);
    }

    .head {
        display: flex;
        align-items: center;
        gap: 6px;
        padding: 12px 14px 8px;

        .title {
            flex: 1;
            display: flex;
            align-items: center;
            gap: 8px;
            font: 600 15px var(--wg-sans);

            min-width: 0;
            white-space: nowrap;

            :global(svg) {
                flex: none;
                color: var(--wg-accent);
            }

            .shell {
                min-width: 0;
                overflow: hidden;
                text-overflow: ellipsis;
                font-weight: 500;
                color: var(--wg-muted);
            }
        }
    }

    .icon-btn {
        display: grid;
        place-items: center;
        width: 30px;
        height: 30px;
        border-radius: 7px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        cursor: pointer;

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }

        &:disabled {
            opacity: 0.4;
            cursor: default;
        }
    }

    .controls {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 0 14px 8px;
    }

    .model {
        flex: 1;
        min-width: 0;
        margin: 0;

        select {
            width: 100%;
            height: 34px;
            padding: 0 28px 0 10px;
            border-radius: 8px;
            border: 1px solid var(--wg-line-strong);
            background-color: var(--wg-bg);
            color: var(--wg-text);
            font: 500 12.5px var(--wg-mono);
            text-overflow: ellipsis;
            appearance: none;
            background-image: linear-gradient(
                    45deg,
                    transparent 50%,
                    var(--wg-muted) 50%
                ),
                linear-gradient(135deg, var(--wg-muted) 50%, transparent 50%);
            background-position:
                calc(100% - 15px) 50%,
                calc(100% - 10px) 50%;
            background-size: 5px 5px;
            background-repeat: no-repeat;
            cursor: pointer;

            &:focus {
                outline: 2px solid var(--wg-accent-soft);
                border-color: var(--wg-accent);
            }
        }
    }

    .auto {
        flex: none;
        display: flex;
        align-items: center;
        gap: 8px;
        background: none;
        border: 0;
        padding: 4px 0;
        cursor: pointer;
        font: 500 12.5px var(--wg-sans);
        color: var(--wg-text);
    }

    .track {
        position: relative;
        flex: none;
        width: 32px;
        height: 18px;
        border-radius: 99px;
        background: var(--wg-line-strong);
        transition: background 0.15s;

        .knob {
            position: absolute;
            top: 2px;
            left: 2px;
            width: 14px;
            height: 14px;
            border-radius: 99px;
            background: #fff;
            box-shadow: 0 1px 2px rgba(0, 0, 0, 0.2);
            transition: left 0.15s;
        }

        &.on {
            background: var(--wg-accent);

            .knob {
                left: 16px;
            }
        }
    }

    .auto-note {
        display: flex;
        align-items: flex-start;
        gap: 6px;
        margin: 0 14px 8px;
        padding: 7px 9px;
        border-radius: 8px;
        background: var(--wg-accent-soft);
        color: var(--wg-text);
        font-size: 12px;
        line-height: 1.4;

        :global(svg) {
            flex: none;
            margin-top: 1px;
            color: var(--wg-accent);
        }
    }

    .convo {
        flex: 1;
        min-height: 0;
        overflow-y: auto;
        padding: 10px 14px 14px;
        border-top: 1px solid var(--wg-line);
        display: flex;
        flex-direction: column;
        gap: 12px;
        overscroll-behavior: contain;
    }

    .empty {
        margin: auto 0;
        padding: 16px 4px;
        text-align: center;
        color: var(--wg-muted);
        font-size: 13px;

        .empty-icon {
            display: inline-grid;
            place-items: center;
            width: 44px;
            height: 44px;
            border-radius: 12px;
            background: var(--wg-accent-soft);
            color: var(--wg-accent);
            margin-bottom: 10px;
        }

        .empty-title {
            font: 600 14.5px var(--wg-sans);
            color: var(--wg-text);
            margin-bottom: 4px;
        }

        p {
            margin: 0 auto 12px;
            max-width: 300px;
            line-height: 1.45;
        }

        .small {
            font-size: 12px;
            margin-top: 12px;
        }
    }

    .examples {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 6px;
    }

    .example {
        max-width: 100%;
        padding: 6px 12px;
        border-radius: 99px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-bg);
        color: var(--wg-text);
        font-size: 12.5px;
        cursor: pointer;

        &:hover {
            border-color: var(--wg-accent);
        }
    }

    .user {
        display: flex;
        justify-content: flex-end;

        .bubble {
            max-width: 88%;
            padding: 8px 12px;
            border-radius: 14px 14px 4px 14px;
            background: var(--wg-accent);
            color: var(--wg-accent-ink);
            font-size: 13.5px;
            line-height: 1.45;
            white-space: pre-wrap;
            word-break: break-word;
        }
    }

    .assistant {
        display: flex;
        gap: 8px;
        min-width: 0;

        .avatar {
            flex: none;
            display: grid;
            place-items: center;
            width: 24px;
            height: 24px;
            border-radius: 7px;
            background: var(--wg-accent-soft);
            color: var(--wg-accent);
        }
    }

    .a-body {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 8px;
    }

    .a-text {
        font-size: 13.5px;
        line-height: 1.5;
        white-space: pre-wrap;
        word-break: break-word;
        padding-top: 2px;
    }

    .done-pill {
        align-self: flex-start;
        padding: 2px 9px;
        border-radius: 99px;
        font: 600 11px var(--wg-sans);
        color: var(--wg-ok);
        background: color-mix(in oklch, var(--wg-ok) 14%, transparent);
    }

    .cards {
        display: flex;
        flex-direction: column;
        gap: 8px;
    }

    .pause {
        font-size: 12px;
        line-height: 1.4;
        color: var(--wg-warn);
        padding: 6px 9px;
        border-radius: 8px;
        background: var(--wg-warn-soft);
    }

    .run-all {
        display: flex;
        justify-content: flex-end;
    }

    .btn-run-all {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 30px;
        padding: 0 12px;
        border-radius: 8px;
        border: 1px solid var(--wg-accent);
        background: transparent;
        color: var(--wg-accent);
        font-size: 12.5px;
        font-weight: 600;
        cursor: pointer;

        &:hover:not(:disabled) {
            background: var(--wg-accent-soft);
        }

        &:disabled {
            opacity: 0.5;
            cursor: not-allowed;
        }
    }

    .notice {
        display: flex;
        align-items: center;
        justify-content: center;
        flex-wrap: wrap;
        gap: 6px;
        font-size: 12px;
        color: var(--wg-muted);
        text-align: center;

        &.error {
            justify-content: flex-start;
            text-align: left;
            padding: 8px 10px;
            border-radius: 8px;
            background: var(--wg-danger-soft);
            color: var(--wg-danger);

            span {
                flex: 1;
                min-width: 0;
            }
        }
    }

    .link-btn {
        padding: 0;
        border: 0;
        background: none;
        color: var(--wg-accent);
        font-size: 12px;
        font-weight: 600;
        cursor: pointer;
        text-decoration: underline;
        text-underline-offset: 2px;

        &:disabled {
            opacity: 0.5;
        }
    }

    .working {
        display: flex;
        align-items: center;
        gap: 8px;
        min-width: 0;
        font-size: 12.5px;
        color: var(--wg-muted);

        code {
            min-width: 0;
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
            font: 500 12px var(--wg-mono);
            color: var(--wg-text);
            background: none;
        }

        :global(.spin) {
            flex: none;
            color: var(--wg-accent);
            animation: ai-panel-spin 1s linear infinite;
        }
    }

    @keyframes ai-panel-spin {
        to {
            transform: rotate(360deg);
        }
    }

    .composer {
        flex: none;
        padding: 10px 12px;
        padding-bottom: calc(10px + env(safe-area-inset-bottom, 0px));
        border-top: 1px solid var(--wg-line);
    }

    .composer-note {
        font-size: 12px;
        color: var(--wg-warn);
        margin: 0 2px 6px;
    }

    .input-wrap {
        display: flex;
        align-items: flex-end;
        gap: 6px;
        padding: 5px 5px 5px 12px;
        border-radius: 12px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-bg);

        &:focus-within {
            border-color: var(--wg-accent);
            box-shadow: 0 0 0 3px var(--wg-accent-soft);
        }

        textarea {
            flex: 1;
            min-width: 0;
            resize: none;
            border: 0;
            outline: 0;
            background: transparent;
            color: var(--wg-text);
            font: 400 14px/1.45 var(--wg-sans);
            padding: 5px 0;
            max-height: 140px;

            &::placeholder {
                color: var(--wg-muted);
            }
        }
    }

    .send {
        flex: none;
        display: grid;
        place-items: center;
        width: 32px;
        height: 32px;
        border-radius: 9px;
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        cursor: pointer;

        &:disabled {
            opacity: 0.4;
            cursor: default;
        }

        &.stop {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
        }
    }

    .visually-hidden {
        position: absolute;
        width: 1px;
        height: 1px;
        overflow: hidden;
        clip: rect(0 0 0 0);
    }
</style>
