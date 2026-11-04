<script lang="ts">
    import {
        CircleCheck,
        CircleX,
        Copy,
        LoaderCircle,
        Pencil,
        Play,
        RotateCcw,
        SendHorizontal,
        ShieldCheck,
        Sparkles,
        Square,
        TriangleAlert,
        Wrench,
    } from '@lucide/svelte'
    import { showToast } from 'common/ui/toast'
    import {
        type AiAvailability,
        type AiModelInfo,
        type AiSqlRun,
        type AiSqlTurn,
        aiSql,
    } from 'gateway/lib/ai'
    import { tick } from 'svelte'
    import type {
        DbAiContext,
        DbAiView,
        DbConsoleInfo,
        DbQueryResult,
    } from './types'

    interface Props {
        ai: DbAiContext
        info: DbConsoleInfo
        availability: AiAvailability
        /** The table / column listing sent with each question */
        schemaText: () => Promise<string>
        /** The statement currently in the SQL editor */
        editorSql: () => string
        /** The open table and the schemas being browsed */
        view: () => DbAiView
        /** Runs a statement in the console; `null` if the user cancelled it */
        onRun: (sql: string) => Promise<DbQueryResult | null>
        /** Opens a statement in the SQL editor */
        onEdit: (sql: string) => void
    }

    const {
        ai,
        info,
        availability,
        schemaText,
        editorSql,
        view,
        onRun,
        onEdit,
    }: Props = $props()

    const MODEL_KEY = 'warpgateAiModel'
    const AUTO_KEY = 'warpgateAiSqlAuto'
    const SAMPLE_ROWS = 50
    const SAMPLE_CELL_CHARS = 200
    const SAMPLE_MAX_CHARS = 8000
    /** Read-only statements run in a row before the loop waits for a click */
    const MAX_AUTO_ROUNDS = 8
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
    // On unless the user turned it off
    let autoPref = $state(readStorage(AUTO_KEY) !== '0')
    const autoRun = $derived(availability.allow_auto_run && autoPref)

    type RunState =
        | { state: 'idle' }
        | { state: 'running' }
        | { state: 'cancelled' }
        | { state: 'done'; ok: boolean; text: string; failed: boolean }

    type Entry =
        | { id: number; kind: 'user'; text: string }
        | {
              id: number
              kind: 'assistant'
              text: string
              sql: string | null
              readOnly: boolean
              run: RunState
              /** Auto-run stopped here after MAX_AUTO_ROUNDS */
              paused: boolean
          }
        | { id: number; kind: 'error'; text: string }
    type AssistantEntry = Extract<Entry, { kind: 'assistant' }>

    let entries = $state<Entry[]>([])
    /** What the model is shown: the conversation in chronological order */
    let turns: AiSqlTurn[] = []
    let nextId = 0
    /** What the loop is doing; null when it waits for the user */
    let busy = $state<'asking' | 'running' | 'reading' | null>(null)
    /** Bumped by stop()/reset() so stale async work can tell it was cancelled */
    let generation = 0
    let input = $state('')
    let inputEl: HTMLTextAreaElement | undefined = $state()
    let scroller: HTMLDivElement | undefined = $state()
    let abort: AbortController | null = null

    const canSend = $derived(!!model && !busy && !!input.trim())

    function scrollToEnd() {
        void tick().then(() => {
            scroller?.scrollTo({ top: scroller.scrollHeight })
        })
    }

    function messageOf(e: unknown): string {
        return e instanceof Error ? e.message : String(e)
    }

    function selectModel(key: string) {
        selectedKey = key
        writeStorage(MODEL_KEY, key)
    }

    function toggleAuto() {
        autoPref = !autoPref
        writeStorage(AUTO_KEY, autoPref ? '1' : '0')
    }

    function sampleOf(result: DbQueryResult): string {
        const cell = (v: string | null) =>
            v === null
                ? 'NULL'
                : [...v.replace(/[\t\n\r]/g, ' ')]
                      .slice(0, SAMPLE_CELL_CHARS)
                      .join('')
        let out = result.columns.map(c => c.name).join('\t')
        for (const row of result.rows.slice(0, SAMPLE_ROWS)) {
            const line = row.map(cell).join('\t')
            if (out.length + line.length + 1 > SAMPLE_MAX_CHARS) {
                break
            }
            out += `\n${line}`
        }
        return out
    }

    function runTurn(sql: string, result: DbQueryResult): AiSqlRun {
        if (result.kind === 'rows') {
            return {
                sql,
                status: 'rows',
                row_count: result.rows.length,
                truncated: result.truncated,
                columns: result.columns.map(c => c.name).slice(0, 1000),
                message: result.message ?? undefined,
                // Row values only leave the browser if the admin allows it
                sample: availability.send_terminal_output
                    ? sampleOf(result)
                    : undefined,
            }
        }
        if (result.kind === 'ok') {
            return {
                sql,
                status: 'ok',
                rows_affected: result.rows_affected ?? 0,
                message: result.message ?? undefined,
            }
        }
        return {
            sql,
            status: 'error',
            message: (result.message ?? 'Query failed').slice(0, 8000),
        }
    }

    function describeRun(result: DbQueryResult): RunState {
        switch (result.kind) {
            case 'rows': {
                const n = result.rows.length
                return {
                    state: 'done',
                    ok: true,
                    failed: false,
                    text: `${n}${result.truncated ? '+' : ''} row${n === 1 ? '' : 's'} · ${result.elapsed_ms} ms`,
                }
            }
            case 'ok': {
                const n = result.rows_affected ?? 0
                return {
                    state: 'done',
                    ok: true,
                    failed: false,
                    text: `${n} row${n === 1 ? '' : 's'} affected · ${result.elapsed_ms} ms`,
                }
            }
            default:
                return {
                    state: 'done',
                    ok: false,
                    failed: true,
                    text: result.message ?? 'Query failed',
                }
        }
    }

    /** Runs a proposal in the console; true if it ran (even if it failed) */
    async function runEntry(entry: AssistantEntry): Promise<boolean> {
        if (!entry.sql) {
            return false
        }
        const sql = entry.sql
        const gen = generation
        entry.run = { state: 'running' }
        entry.paused = false
        let result: DbQueryResult | null = null
        try {
            result = await onRun(sql)
        } catch (e) {
            entry.run = {
                state: 'done',
                ok: false,
                failed: true,
                text: messageOf(e),
            }
            return false
        }
        if (!result) {
            entry.run = { state: 'cancelled' }
            return false
        }
        entry.run = describeRun(result)
        turns.push({ kind: 'run', ...runTurn(sql, result) })
        return gen === generation
    }

    /** One request: the user's question, or (null) the last run to assess */
    async function request(
        question: string | null,
    ): Promise<AssistantEntry | null> {
        if (!model) {
            return null
        }
        const gen = generation
        const controller = new AbortController()
        abort = controller
        try {
            let schema = ''
            try {
                schema = await schemaText()
            } catch {
                // ask without the listing; the model will say what it's missing
            }
            const editor = editorSql().trim()
            const { openTable, openTableColumns, openSchemas } = view()
            const response = await aiSql(
                {
                    provider_id: model.provider_id,
                    model: model.model,
                    session_id: ai.sessionId,
                    engine: ai.engine,
                    question: question ?? undefined,
                    history: turns,
                    server_version: ai.serverVersion ?? undefined,
                    database: info.database || undefined,
                    current_schema: info.schema ?? undefined,
                    schema: schema || undefined,
                    editor_sql: editor ? editor.slice(0, 20000) : undefined,
                    open_table: openTable ?? undefined,
                    open_table_columns:
                        openTableColumns?.slice(0, 20000) ?? undefined,
                    open_schemas: openSchemas.slice(0, 100),
                },
                controller.signal,
            )
            if (gen !== generation) {
                return null
            }
            if (question !== null) {
                turns.push({ kind: 'user', text: question })
            }
            turns.push({
                kind: 'assistant',
                text: response.message,
                sql: response.sql ?? undefined,
            })
            entries.push({
                id: nextId++,
                kind: 'assistant',
                text: response.message,
                sql: response.sql,
                readOnly: response.read_only,
                run: { state: 'idle' },
                paused: false,
            })
            scrollToEnd()
            const entry = entries[entries.length - 1]
            return entry?.kind === 'assistant' ? entry : null
        } catch (e) {
            if (gen === generation && !controller.signal.aborted) {
                entries.push({
                    id: nextId++,
                    kind: 'error',
                    text: messageOf(e),
                })
            }
            return null
        } finally {
            if (abort === controller) {
                abort = null
            }
        }
    }

    /**
     * Like the terminal assistant: read-only proposals run right away and
     * every result goes back to the AI, until it answers without a statement,
     * a statement needs the user's click, or after MAX_AUTO_ROUNDS.
     */
    async function converse(question: string | null) {
        const gen = generation
        let autoRounds = 0
        let next = question
        try {
            for (;;) {
                busy = next === null ? 'reading' : 'asking'
                const entry = await request(next)
                next = null
                if (!entry || gen !== generation) {
                    return
                }
                if (!entry.sql || !entry.readOnly || !autoRun) {
                    return
                }
                if (autoRounds >= MAX_AUTO_ROUNDS) {
                    entry.paused = true
                    return
                }
                autoRounds++
                busy = 'running'
                if (!(await runEntry(entry)) || gen !== generation) {
                    return
                }
            }
        } finally {
            if (gen === generation) {
                busy = null
                scrollToEnd()
            }
        }
    }

    function ask(question: string) {
        const text = question.trim()
        if (!text || !model || busy) {
            return
        }
        entries.push({ id: nextId++, kind: 'user', text })
        scrollToEnd()
        void converse(text)
    }

    /** The Run button: the user's go-ahead, so the AI then reads the result */
    async function runClicked(entry: AssistantEntry) {
        if (busy) {
            return
        }
        const gen = generation
        busy = 'running'
        const ran = await runEntry(entry)
        if (gen !== generation) {
            return
        }
        if (ran && model) {
            await converse(null)
        } else {
            busy = null
        }
    }

    function send() {
        if (!canSend) {
            return
        }
        const text = input
        input = ''
        autosize()
        ask(text)
    }

    function stop() {
        generation++
        abort?.abort()
        abort = null
        busy = null
        entries.push({ id: nextId++, kind: 'error', text: 'Stopped.' })
    }

    function reset() {
        generation++
        abort?.abort()
        abort = null
        entries = []
        turns = []
        busy = null
        inputEl?.focus()
    }

    function onKeydown(e: KeyboardEvent) {
        if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
            e.preventDefault()
            send()
        }
    }

    function autosize() {
        void tick().then(() => {
            if (!inputEl) {
                return
            }
            inputEl.style.height = 'auto'
            inputEl.style.height = `${Math.min(inputEl.scrollHeight, 140)}px`
        })
    }

    async function copy(text: string) {
        try {
            await navigator.clipboard.writeText(text)
            showToast('Copied')
        } catch {
            showToast("Couldn't access the clipboard")
        }
    }

    const EXAMPLES = [
        'What are the 10 biggest tables?',
        'Show the latest 20 rows of the most recently updated table',
    ]
</script>

<div class="ai-panel">
    <div class="ai-bar">
        <label class="model-pick" title="Model">
            <Sparkles size={13} />
            <select
                value={model ? modelKey(model) : ''}
                onchange={e => selectModel(e.currentTarget.value)}
                aria-label="AI model"
            >
                {#each availability.models as m (modelKey(m))}
                    <option value={modelKey(m)}>
                        {availability.models.some(
                            x => x.provider_id !== m.provider_id,
                        )
                            ? `${m.provider_name} · ${m.model}`
                            : m.model}
                    </option>
                {/each}
            </select>
        </label>
        <span class="spacer"></span>
        {#if availability.allow_auto_run}
            <button
                type="button"
                class="toggle"
                class:on={autoRun}
                aria-pressed={autoRun}
                onclick={toggleAuto}
                title="Run read-only queries right away and let the AI answer from their results"
            >
                <ShieldCheck size={13} />Auto-run reads
            </button>
        {/if}
        {#if entries.length}
            <button
                type="button"
                class="small-btn"
                onclick={reset}
                title="Start a new conversation"
                aria-label="New conversation"
            >
                <RotateCcw size={13} />
            </button>
        {/if}
    </div>

    <div class="messages" bind:this={scroller}>
        {#if !entries.length}
            <div class="intro">
                <div class="intro-icon"><Sparkles size={18} /></div>
                <p>
                    Ask for data in plain language. The assistant sees the
                    tables and columns of <b>{info.database || info.name}</b>
                    (the table you have open first)
                    {availability.send_terminal_output
                        ? ' and the first rows of results you run from here'
                        : ', never the rows'}. Read-only queries run right away
                    and it answers from the results; anything that may change
                    data waits for you to run it.
                </p>
                <div class="examples">
                    {#each EXAMPLES as example (example)}
                        <button
                            type="button"
                            onclick={() => {
                                input = example
                                inputEl?.focus()
                            }}
                        >
                            {example}
                        </button>
                    {/each}
                </div>
            </div>
        {/if}
        {#each entries as entry (entry.id)}
            {#if entry.kind === 'user'}
                <div class="msg user">{entry.text}</div>
            {:else if entry.kind === 'error'}
                <div class="msg error">
                    <TriangleAlert size={14} />{entry.text}
                </div>
            {:else}
                <div class="msg assistant">
                    {#if entry.text}
                        <div class="text">{entry.text}</div>
                    {/if}
                    {#if entry.sql}
                        <div class="sql-card">
                            <div class="sql-head">
                                {#if entry.readOnly}
                                    <span class="badge ok"
                                        ><ShieldCheck
                                            size={12}
                                        />Read-only</span
                                    >
                                {:else}
                                    <span
                                        class="badge warn"
                                        title="Warpgate can't confirm this statement only reads data"
                                        ><TriangleAlert size={12} />May modify
                                        data</span
                                    >
                                {/if}
                                <span class="spacer"></span>
                                <button
                                    type="button"
                                    class="icon-btn"
                                    title="Copy"
                                    aria-label="Copy SQL"
                                    onclick={() => copy(entry.sql ?? '')}
                                >
                                    <Copy size={13} />
                                </button>
                                <button
                                    type="button"
                                    class="icon-btn"
                                    title="Edit in the SQL editor"
                                    aria-label="Edit in the SQL editor"
                                    onclick={() => onEdit(entry.sql ?? '')}
                                >
                                    <Pencil size={13} />
                                </button>
                                <button
                                    type="button"
                                    class="run-btn"
                                    class:danger={!entry.readOnly}
                                    disabled={!!busy ||
                                        entry.run.state === 'running'}
                                    onclick={() => runClicked(entry)}
                                >
                                    {#if entry.run.state === 'running'}
                                        <LoaderCircle size={13} class="spin" />
                                    {:else}
                                        <Play size={13} />
                                    {/if}
                                    {entry.run.state === 'done'
                                        ? 'Run again'
                                        : 'Run'}
                                </button>
                            </div>
                            <pre class="sql">{entry.sql}</pre>
                            {#if entry.run.state === 'done'}
                                <div
                                    class="run-status"
                                    class:failed={entry.run.failed}
                                >
                                    {#if entry.run.ok}
                                        <CircleCheck size={13} />
                                    {:else}
                                        <CircleX size={13} />
                                    {/if}
                                    <span>{entry.run.text}</span>
                                    {#if entry.run.failed}
                                        <button
                                            type="button"
                                            class="fix-btn"
                                            disabled={!!busy}
                                            onclick={() =>
                                                ask(
                                                    'That statement failed. Explain the error and fix it.',
                                                )}
                                        >
                                            <Wrench size={12} />Fix with AI
                                        </button>
                                    {/if}
                                </div>
                            {:else if entry.run.state === 'cancelled'}
                                <div class="run-status">Not run</div>
                            {:else if entry.paused}
                                <div class="run-status">
                                    Paused after {MAX_AUTO_ROUNDS} queries in a
                                    row. Run it to continue.
                                </div>
                            {/if}
                        </div>
                    {/if}
                </div>
            {/if}
        {/each}
        {#if busy && busy !== 'running'}
            <div class="msg thinking">
                <LoaderCircle size={14} class="spin" />
                {busy === 'reading' ? 'Reading the result…' : 'Thinking…'}
            </div>
        {/if}
    </div>

    <div class="composer">
        <textarea
            bind:this={inputEl}
            bind:value={input}
            oninput={autosize}
            onkeydown={onKeydown}
            rows="1"
            placeholder={model
                ? 'Ask about your data…'
                : 'No AI model is available'}
            disabled={!model}
            aria-label="Question for the AI"
        ></textarea>
        {#if busy}
            <button
                type="button"
                class="send-btn stop"
                onclick={stop}
                aria-label="Stop"
                title="Stop"
            >
                <Square size={14} />
            </button>
        {:else}
            <button
                type="button"
                class="send-btn"
                onclick={send}
                disabled={!canSend}
                aria-label="Send"
                title="Send (Enter)"
            >
                <SendHorizontal size={15} />
            </button>
        {/if}
    </div>
</div>

<style lang="scss">
    .ai-panel {
        display: flex;
        flex-direction: column;
        height: clamp(240px, 42vh, 480px);
        min-height: 0;
    }

    button {
        cursor: pointer;
        font-family: var(--wg-sans);

        &:disabled {
            cursor: default;
            opacity: 0.6;
        }
    }

    .spacer {
        flex: 1;
    }

    .ai-bar {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 0 12px 8px;
        flex: none;
    }

    .model-pick {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        min-width: 0;
        margin: 0;
        color: var(--wg-accent-strong);

        select {
            min-width: 0;
            max-width: 260px;
            height: 30px;
            padding: 0 6px;
            border-radius: 7px;
            border: 1px solid var(--wg-line-strong);
            background: var(--wg-bg);
            color: var(--wg-text);
            font: 400 12px var(--wg-mono);
        }
    }

    .toggle,
    .small-btn {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        height: 30px;
        padding: 0 9px;
        border-radius: 7px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-muted);
        font: 500 12px var(--wg-sans);
        white-space: nowrap;
        flex: none;
    }

    .toggle.on {
        border-color: var(--wg-accent);
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
    }

    .messages {
        flex: 1;
        min-height: 0;
        overflow: auto;
        margin: 0 12px;
        padding: 10px;
        border-radius: 10px 10px 0 0;
        border: 1px solid var(--wg-line);
        border-bottom: 0;
        background: var(--wg-bg);
        display: flex;
        flex-direction: column;
        gap: 10px;
    }

    .intro {
        margin: auto 0;
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 10px;
        text-align: center;
        color: var(--wg-muted);
        font-size: 13px;
        line-height: 1.5;

        p {
            margin: 0;
            max-width: 520px;
        }

        b {
            color: var(--wg-text);
            font-family: var(--wg-mono);
            font-weight: 600;
        }
    }

    .intro-icon {
        width: 36px;
        height: 36px;
        border-radius: 10px;
        display: grid;
        place-items: center;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
    }

    .examples {
        display: flex;
        flex-wrap: wrap;
        justify-content: center;
        gap: 6px;

        button {
            padding: 6px 10px;
            border-radius: 99px;
            border: 1px solid var(--wg-line-strong);
            background: var(--wg-surface);
            color: var(--wg-text);
            font-size: 12px;
        }
    }

    .msg {
        max-width: 100%;
        font-size: 13px;
        line-height: 1.5;
        white-space: pre-wrap;
        word-break: break-word;

        &.user {
            align-self: flex-end;
            max-width: 85%;
            padding: 7px 11px;
            border-radius: 12px 12px 3px 12px;
            background: var(--wg-accent);
            color: var(--wg-accent-ink);
        }

        &.error {
            display: flex;
            gap: 6px;
            align-items: flex-start;
            color: var(--wg-danger);

            :global(svg) {
                flex: none;
                margin-top: 3px;
            }
        }

        &.thinking {
            display: flex;
            align-items: center;
            gap: 6px;
            color: var(--wg-muted);
        }

        &.assistant {
            display: flex;
            flex-direction: column;
            gap: 8px;
        }
    }

    :global(.ai-panel .spin) {
        animation: ai-spin 0.9s linear infinite;
    }

    @keyframes ai-spin {
        to {
            transform: rotate(360deg);
        }
    }

    .sql-card {
        border: 1px solid var(--wg-line-strong);
        border-radius: 10px;
        background: var(--wg-surface);
        overflow: hidden;
        white-space: normal;
    }

    .sql-head {
        display: flex;
        align-items: center;
        gap: 4px;
        padding: 6px 6px 6px 10px;
        border-bottom: 1px solid var(--wg-line);
    }

    .badge {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        font: 600 11px var(--wg-sans);
        padding: 3px 8px;
        border-radius: 99px;

        &.ok {
            background: color-mix(in oklch, var(--wg-ok) 14%, transparent);
            color: var(--wg-text);

            :global(svg) {
                color: var(--wg-ok);
            }
        }

        &.warn {
            background: var(--wg-warn-soft);
            color: var(--wg-text);

            :global(svg) {
                color: var(--wg-warn);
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

        &:hover {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }
    }

    .run-btn {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 30px;
        padding: 0 11px;
        border-radius: 7px;
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        font: 600 12px var(--wg-sans);

        &.danger {
            background: var(--wg-danger);
            color: #fff;
        }
    }

    .sql {
        margin: 0;
        padding: 10px 12px;
        max-height: 220px;
        overflow: auto;
        font: 400 12.5px/1.55 var(--wg-mono);
        white-space: pre-wrap;
        word-break: break-word;
        color: var(--wg-text);
    }

    .run-status {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px;
        padding: 7px 10px;
        border-top: 1px solid var(--wg-line);
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);

        :global(svg) {
            color: var(--wg-ok);
            flex: none;
        }

        span {
            flex: 1 1 160px;
            min-width: 0;
            white-space: pre-wrap;
            word-break: break-word;
        }

        &.failed {
            color: var(--wg-danger);

            :global(svg) {
                color: var(--wg-danger);
            }
        }
    }

    .fix-btn {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        height: 26px;
        padding: 0 9px;
        border-radius: 7px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 500 12px var(--wg-sans);

        :global(svg) {
            color: var(--wg-accent-strong) !important;
        }
    }

    .composer {
        display: flex;
        align-items: flex-end;
        gap: 8px;
        margin: 0 12px 12px;
        padding: 8px;
        border-radius: 0 0 10px 10px;
        border: 1px solid var(--wg-line);
        background: var(--wg-bg);
        flex: none;

        &:focus-within {
            border-color: var(--wg-accent);
        }

        textarea {
            flex: 1;
            min-width: 0;
            resize: none;
            max-height: 140px;
            padding: 6px 4px;
            border: 0;
            background: transparent;
            color: var(--wg-text);
            font: 400 14px/1.45 var(--wg-sans);
            outline: none;
        }
    }

    .send-btn {
        display: grid;
        place-items: center;
        width: 34px;
        height: 34px;
        border-radius: 9px;
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        flex: none;

        &.stop {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }
    }

    @media (max-width: 860px) {
        .ai-panel {
            height: clamp(260px, 55dvh, 560px);
        }
    }
</style>
