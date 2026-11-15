<script lang="ts">
    import {
        ArrowLeft,
        ChevronRight,
        CircleCheck,
        Code,
        Copy,
        Database,
        Download,
        Eye,
        History,
        Info,
        LoaderCircle,
        Play,
        Power,
        Search,
        Sparkles,
        Table,
        TriangleAlert,
        X,
    } from '@lucide/svelte'
    import ThemeToggle from 'common/shell/ThemeToggle.svelte'
    import Toaster from 'common/ui/Toaster.svelte'
    import { showToast } from 'common/ui/toast'
    import { type AiAvailability, getAiModels } from 'gateway/lib/ai'
    import { onMount, type Snippet } from 'svelte'
    import AiQueryPanel from './AiQueryPanel.svelte'
    import CellDialog from './CellDialog.svelte'
    import {
        formatCompact,
        isNumericType,
        loadHistory,
        previewQuery,
        pushHistory,
        resultToCsv,
        resultToTsv,
    } from './sql'
    import {
        type DbAdapter,
        type DbAiView,
        type DbConsolePersistence,
        type DbQueryResult,
        type DbSavedState,
        type DbSchemaColumn,
        type DbTable,
        type DbTableStructure,
        errorResult,
    } from './types'

    interface Props {
        adapter: DbAdapter
        /** Called once the adapter has been closed */
        onClose: () => void
        /** Keeps the queries in a saved (possibly shared) session */
        persistence?: DbConsolePersistence
        /** Extra header controls (the session's name and sharing) */
        headerExtra?: Snippet
    }

    const { adapter, onClose, persistence, headerExtra }: Props = $props()
    // svelte-ignore state_referenced_locally
    const readOnly = persistence?.readOnly ?? false
    // svelte-ignore state_referenced_locally
    let info = $state(adapter.info)
    // svelte-ignore state_referenced_locally
    const { engine, local, historyKey } = adapter.info

    const ENGINE_HUES = { MySql: 60, Postgres: 295, Sqlite: 200 }
    const tileStyle = `color: oklch(var(--wg-kind-fg-l) 0.12 ${ENGINE_HUES[engine]}); background: oklch(var(--wg-kind-bg-l) var(--wg-kind-bg-c) ${ENGINE_HUES[engine]});`
    const backLabel = local ? 'Close viewer' : 'Back to targets'
    const closeLabel = local ? 'Close' : 'Disconnect'
    const shortcut = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘↵' : 'Ctrl↵'

    let tab = $state<'tables' | 'query'>('query')
    /** The editor box: the SQL editor or the AI query assistant */
    let mode = $state<'sql' | 'ai'>('sql')
    let aiAvailability = $state<AiAvailability | null>(null)
    const aiReady = $derived(
        !!adapter.ai &&
            !!aiAvailability?.enabled &&
            aiAvailability.models.length > 0,
    )

    let databases = $state<string[] | null>(null)
    let switching = $state(false)
    /** Schema groups the user opened or closed (default: see `isOpen`) */
    let schemaOpen = $state<Record<string, boolean>>({})

    let cell = $state<{ row: number; column: number | null } | null>(null)
    let tables = $state<DbTable[] | null>(null)
    let tablesError = $state<string | null>(null)
    let filter = $state('')
    let selected = $state<DbTable | null>(null)

    // svelte-ignore state_referenced_locally
    let sql = $state(
        persistence
            ? (persistence.initial?.sql ?? '')
            : (loadHistory(historyKey)[0] ?? ''),
    )
    let running = $state(false)
    let result = $state<DbQueryResult | null>(null)
    let resultName = $state('query')
    let confirmSql = $state<string | null>(null)
    let confirmMessage = $state<string | null>(null)

    let view = $state<'results' | 'structure'>('results')
    let structure = $state<DbTableStructure | null>(null)
    let structureError = $state<string | null>(null)
    let structureLoading = $state(false)

    let history = $state(loadHistory(historyKey))
    let historyOpen = $state(false)
    let closing = $state(false)
    let editor: HTMLTextAreaElement | undefined = $state()

    const filteredTables = $derived.by(() => {
        const q = filter.trim().toLowerCase()
        return (tables ?? []).filter(
            t => !q || t.name.toLowerCase().includes(q),
        )
    })

    const grouped = $derived((tables ?? []).some(t => t.schema))

    /** Tables by schema, the current schema first */
    const schemaGroups = $derived.by(() => {
        const groups = new Map<string, DbTable[]>()
        for (const t of filteredTables) {
            const key = t.schema ?? ''
            let list = groups.get(key)
            if (!list) {
                list = []
                groups.set(key, list)
            }
            list.push(t)
        }
        return [...groups]
            .map(([schema, list]) => ({ schema, tables: list }))
            .sort((a, b) =>
                a.schema === info.schema
                    ? -1
                    : b.schema === info.schema
                      ? 1
                      : a.schema.localeCompare(b.schema),
            )
    })

    const schemaCount = $derived(
        new Set((tables ?? []).map(t => t.schema ?? '')).size,
    )

    function isOpen(schema: string): boolean {
        if (filter.trim()) {
            return true
        }
        const explicit = schemaOpen[schema]
        if (explicit !== undefined) {
            return explicit
        }
        // A few schemas: all open. Many: only the current one (or the first)
        if (schemaGroups.length <= 3) {
            return true
        }
        const current = schemaGroups.some(g => g.schema === info.schema)
            ? info.schema
            : schemaGroups[0]?.schema
        return schema === current
    }

    function toggleSchema(schema: string) {
        schemaOpen[schema] = !isOpen(schema)
    }

    const statusText = $derived.by(() => {
        if (view === 'structure') {
            return ''
        }
        if (running) {
            return 'Running…'
        }
        if (!result) {
            return ''
        }
        switch (result.kind) {
            case 'rows': {
                const n = result.rows.length
                return `${n} row${n === 1 ? '' : 's'}${result.truncated ? ' (truncated)' : ''} · ${result.elapsed_ms} ms`
            }
            case 'ok':
                return `${result.elapsed_ms} ms`
            case 'error':
                return 'Query failed'
            default:
                return ''
        }
    })

    const gridColumns = $derived(result?.kind === 'rows' ? result.columns : [])
    const numericColumns = $derived(
        gridColumns.map(c => isNumericType(c.data_type)),
    )

    function messageOf(e: unknown): string {
        return e instanceof Error ? e.message : String(e)
    }

    async function loadTables() {
        tablesError = null
        try {
            tables = await adapter.listTables()
            if (selected) {
                const current = selected
                selected =
                    tables.find(
                        t =>
                            t.name === current.name &&
                            t.schema === current.schema,
                    ) ?? null
            }
        } catch (e) {
            tablesError = messageOf(e)
        }
    }

    async function loadStructure(table: DbTable) {
        structureLoading = true
        structureError = null
        try {
            const s = await adapter.tableStructure(table.name, table.schema)
            if (selected === table) {
                structure = s
            }
        } catch (e) {
            if (selected === table) {
                structure = null
                structureError = messageOf(e)
            }
        } finally {
            structureLoading = false
        }
    }

    /** Waits for the outcome of a statement the AI tab asked to run */
    let runListener: {
        sql: string
        done: (r: DbQueryResult | null) => void
    } | null = null

    function settleListener(text: string | null, r: DbQueryResult | null) {
        if (runListener && (text === null || runListener.sql === text)) {
            runListener.done(r)
            runListener = null
        }
    }

    async function run(confirm = false) {
        const text = (confirm && confirmSql ? confirmSql : sql).trim()
        if (!text || running || readOnly) {
            return
        }
        if (runListener && runListener.sql !== text) {
            // another statement replaced the one the AI tab is waiting for
            settleListener(null, null)
        }
        running = true
        confirmSql = null
        historyOpen = false
        cell = null
        try {
            const r = await adapter.query(text, { confirm })
            if (r.kind === 'needs_confirmation') {
                confirmSql = text
                confirmMessage = r.message
                return
            }
            result = r
            settleListener(text, r)
            view = 'results'
            history = pushHistory(historyKey, text)
            resultName =
                selected &&
                text === previewQuery(engine, selected.name, selected.schema)
                    ? selected.name
                    : 'query'
            if (r.kind === 'ok') {
                // DDL may have added or dropped tables
                schemaCache = null
                void loadTables()
            }
        } catch (e) {
            result = errorResult(messageOf(e))
            settleListener(text, result)
            view = 'results'
        } finally {
            running = false
        }
    }

    function cancelConfirm() {
        confirmSql = null
        settleListener(null, null)
    }

    /** Runs a statement for the AI tab and resolves with its outcome */
    function runFromAi(text: string): Promise<DbQueryResult | null> {
        if (running) {
            return Promise.resolve(null)
        }
        settleListener(null, null)
        return new Promise(resolve => {
            runListener = { sql: text.trim(), done: resolve }
            sql = text
            confirmSql = null
            void run()
        })
    }

    function editFromAi(text: string) {
        sql = text
        confirmSql = null
        mode = 'sql'
        tab = 'query'
        setTimeout(() => editor?.focus())
    }

    let schemaCache: Promise<string> | null = null

    /** `schema.table(column type, …)` lines for the AI, the current schema first */
    function schemaListing(columns: DbSchemaColumn[]): string {
        const tablesByName = new Map<string, string[]>()
        for (const c of columns) {
            const name =
                c.schema && engine === 'Postgres'
                    ? `${c.schema}.${c.table}`
                    : c.table
            let list = tablesByName.get(name)
            if (!list) {
                list = []
                tablesByName.set(name, list)
            }
            list.push(`${c.column} ${c.data_type}`)
        }
        const current = info.schema ? `${info.schema}.` : null
        return [...tablesByName]
            .sort(([a], [b]) => {
                const ac = current !== null && a.startsWith(current)
                const bc = current !== null && b.startsWith(current)
                return ac === bc ? 0 : ac ? -1 : 1
            })
            .map(([name, cols]) => `${name}(${cols.join(', ')})`)
            .join('\n')
    }

    /** The server takes at most this much listing; it ranks what it gets */
    const MAX_LISTING_CHARS = 400_000

    function cappedListing(listing: string): string {
        if (listing.length <= MAX_LISTING_CHARS) {
            return listing
        }
        return listing.slice(0, listing.lastIndexOf('\n', MAX_LISTING_CHARS))
    }

    function schemaText(): Promise<string> {
        schemaCache ??= adapter
            .schemaOverview()
            .then(schemaListing)
            .then(cappedListing)
            .catch(e => {
                schemaCache = null
                throw e
            })
        return schemaCache
    }

    function aiView(): DbAiView {
        const openTable = selected
            ? selected.schema && engine === 'Postgres'
                ? `${selected.schema}.${selected.name}`
                : selected.name
            : null
        const columns =
            structure && selected && structure.name === selected.name
                ? structure.columns
                      .map(c =>
                          [
                              c.name,
                              c.data_type,
                              c.key,
                              c.nullable ? null : 'not null',
                              c.default === null
                                  ? null
                                  : `default ${c.default}`,
                          ]
                              .filter(Boolean)
                              .join(' '),
                      )
                      .join('\n')
                : null
        // All open says nothing about where the user is looking
        const open = filter.trim()
            ? []
            : schemaGroups.filter(g => g.schema && isOpen(g.schema))
        return {
            openTable,
            openTableColumns: columns,
            openSchemas:
                open.length < schemaGroups.length
                    ? open.map(g => g.schema)
                    : [],
        }
    }

    async function loadDatabases() {
        if (!adapter.listDatabases) {
            return
        }
        try {
            const list = await adapter.listDatabases()
            databases = list.includes(info.database)
                ? list
                : [info.database, ...list]
        } catch {
            databases = null
        }
    }

    async function switchDatabase(name: string) {
        if (!adapter.switchDatabase || name === info.database || switching) {
            return
        }
        switching = true
        try {
            await adapter.switchDatabase(name)
            info = adapter.info
            selected = null
            structure = null
            structureError = null
            tables = null
            result = null
            cell = null
            schemaOpen = {}
            schemaCache = null
            filter = ''
            await loadTables()
            showToast(`Switched to ${name}`)
        } catch (e) {
            showToast(`Couldn't switch to ${name}: ${messageOf(e)}`)
        } finally {
            switching = false
        }
    }

    function onGridKey(e: KeyboardEvent) {
        if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault()
            showCell(e.target)
        }
    }

    function openCell(e: MouseEvent) {
        if (window.getSelection()?.toString()) {
            // the user is selecting text, not opening a value
            return
        }
        showCell(e.target)
    }

    function showCell(target: EventTarget | null) {
        const td = (target as Element | null)?.closest?.('td')
        const tr = td?.closest('tr')
        if (!td || !tr || result?.kind !== 'rows') {
            return
        }
        const row = Number(tr.dataset.row)
        const column =
            td.dataset.col === undefined ? null : Number(td.dataset.col)
        if (Number.isInteger(row)) {
            cell = { row, column }
        }
    }

    function openTable(table: DbTable) {
        selected = table
        structure = null
        sql = previewQuery(engine, table.name, table.schema)
        confirmSql = null
        tab = 'query'
        mode = 'sql'
        void loadStructure(table)
        void run()
    }

    function onEditorKey(e: KeyboardEvent) {
        if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
            e.preventDefault()
            void run()
        }
    }

    function pickHistory(entry: string) {
        sql = entry
        confirmSql = null
        historyOpen = false
        editor?.focus()
    }

    async function copyResults() {
        if (result?.kind !== 'rows') {
            showToast('Nothing to copy')
            return
        }
        try {
            await navigator.clipboard.writeText(resultToTsv(result))
            const n = result.rows.length
            showToast(`Copied ${n} row${n === 1 ? '' : 's'}`)
        } catch {
            showToast("Couldn't access the clipboard")
        }
    }

    function exportCsv() {
        if (result?.kind !== 'rows') {
            showToast('Nothing to export')
            return
        }
        const fileName = `${resultName}.csv`
        const url = URL.createObjectURL(
            new Blob([resultToCsv(result)], { type: 'text/csv' }),
        )
        const a = document.createElement('a')
        a.href = url
        a.download = fileName
        a.click()
        setTimeout(() => URL.revokeObjectURL(url), 1000)
        showToast(`Exported ${result.rows.length} rows to ${fileName}`)
    }

    async function close() {
        if (closing) {
            return
        }
        closing = true
        try {
            await adapter.close()
        } finally {
            onClose()
        }
    }

    function onWindowClick(e: MouseEvent) {
        if (
            historyOpen &&
            !(e.target as Element | null)?.closest?.('.history')
        ) {
            historyOpen = false
        }
    }

    // --- Saved session --------------------------------------------------------
    let restored = false
    let lastSaved = ''
    let lastTyped = 0

    function savedState(): DbSavedState {
        return {
            sql,
            database: info.database,
            table: selected
                ? { name: selected.name, schema: selected.schema }
                : null,
            tab,
            mode,
        }
    }

    function applySaved(state: DbSavedState, remote: boolean) {
        if (state.sql !== undefined && state.sql !== sql) {
            // don't pull the text from under someone who is typing
            if (!remote || Date.now() - lastTyped > 4000) {
                sql = state.sql
            }
        }
        if (!remote) {
            tab = state.tab ?? tab
            mode = state.mode ?? mode
        }
        if (state.table && tables) {
            const match = tables.find(
                t =>
                    t.name === state.table?.name &&
                    (t.schema ?? null) === (state.table?.schema ?? null),
            )
            if (match && match !== selected) {
                selected = match
                structure = null
                void loadStructure(match)
            }
        }
        if (
            remote &&
            state.database &&
            state.database !== info.database &&
            adapter.switchDatabase
        ) {
            void switchDatabase(state.database)
        }
        lastSaved = JSON.stringify(savedState())
    }

    $effect(() => {
        const state = savedState()
        const text = JSON.stringify(state)
        if (!persistence || readOnly || !restored || text === lastSaved) {
            return
        }
        lastSaved = text
        persistence.save(state)
    })

    onMount(() => {
        if (!persistence) {
            return
        }
        return persistence.watch(state => applySaved(state, true))
    })

    onMount(() => {
        void loadTables().then(() => {
            if (persistence) {
                if (persistence.initial) {
                    applySaved(persistence.initial, false)
                }
                restored = true
                return
            }
            // A local file is cheap to query: show its first table right away
            const first = tables?.find(t => t.kind === 'table')
            if (local && first && !sql) {
                openTable(first)
            }
        })
        void loadDatabases()
        if (adapter.ai) {
            getAiModels()
                .then(a => (aiAvailability = a))
                .catch(() => (aiAvailability = null))
        }
        editor?.focus()
    })
</script>

<svelte:window onclick={onWindowClick} />

<div class="db-console">
    <header class="db-header">
        <button
            type="button"
            class="icon-btn"
            onclick={close}
            aria-label={backLabel}
            title={backLabel}
        >
            <ArrowLeft size={18} />
        </button>
        <div class="engine-tile" style={tileStyle} aria-hidden="true">
            <Database size={18} />
        </div>
        <div class="head-text">
            <div class="head-name">{info.name}</div>
            <div class="head-sub">{info.subtitle}</div>
        </div>
        {#if headerExtra}
            {@render headerExtra()}
        {/if}
        {#if readOnly}
            <span
                class="pill muted"
                title="This session is shared with you read-only: you see its queries but can't change or run them"
            >
                <Eye size={12} />
                <span class="pill-label">View only</span>
            </span>
        {/if}
        {#if info.production}
            <span
                class="pill warn"
                title="Statements that change data ask for confirmation"
            >
                <TriangleAlert size={12} />
                <span class="pill-label">Production</span>
            </span>
        {/if}
        {#if info.local}
            <span
                class="pill muted"
                title="This is a copy of the file in your browser. Changes are not saved back to the server."
            >
                Local copy
            </span>
        {/if}
        <ThemeToggle />
        <button
            type="button"
            class="close-btn"
            onclick={close}
            disabled={closing}
            aria-label={closeLabel}
        >
            {#if info.local}
                <X size={14} />
            {:else}
                <Power size={14} />
            {/if}
            <span class="desktop-only">{closeLabel}</span>
        </button>
    </header>

    <div class="mobile-tabs" role="tablist">
        <button
            type="button"
            role="tab"
            aria-selected={tab === 'tables'}
            class:active={tab === 'tables'}
            onclick={() => (tab = 'tables')}
        >
            <Table size={15} />Tables
        </button>
        <button
            type="button"
            role="tab"
            aria-selected={tab === 'query' && mode === 'sql'}
            class:active={tab === 'query' && mode === 'sql'}
            onclick={() => {
                tab = 'query'
                mode = 'sql'
            }}
        >
            <Code size={15} />Query
        </button>
        {#if aiReady}
            <button
                type="button"
                role="tab"
                aria-selected={tab === 'query' && mode === 'ai'}
                class:active={tab === 'query' && mode === 'ai'}
                onclick={() => {
                    tab = 'query'
                    mode = 'ai'
                }}
            >
                <Sparkles size={15} />AI query
            </button>
        {/if}
    </div>

    <div class="db-body">
        <aside class="db-aside" class:mobile-hidden={tab !== 'tables'}>
            <div class="aside-top">
                <div class="db-name-row">
                    <Database size={15} />
                    {#if databases && databases.length > 1}
                        <select
                            class="db-select"
                            value={info.database}
                            disabled={switching}
                            onchange={e => {
                                const target = e.currentTarget
                                const name = target.value
                                // stays on the current one until the switch succeeds
                                target.value = info.database
                                void switchDatabase(name)
                            }}
                            aria-label="Database"
                            title="Switch database"
                        >
                            {#each databases as name (name)}
                                <option value={name}>{name}</option>
                            {/each}
                        </select>
                    {:else}
                        <span class="db-name">{info.database}</span>
                    {/if}
                    {#if switching}
                        <LoaderCircle size={14} class="spin" />
                    {:else if info.schema && !grouped}
                        <span class="db-schema">{info.schema}</span>
                    {/if}
                    <span class="spacer"></span>
                    {#if tables}
                        <span class="table-count"
                            >{tables.length}
                            {tables.length === 1 ? 'table' : 'tables'}{grouped
                                ? ` · ${schemaCount} ${schemaCount === 1 ? 'schema' : 'schemas'}`
                                : ''}</span
                        >
                    {/if}
                </div>
                <label class="filter">
                    <Search size={14} />
                    <input
                        bind:value={filter}
                        placeholder="Filter tables"
                        aria-label="Filter tables"
                    >
                </label>
            </div>
            <div class="table-list">
                {#if tablesError}
                    <div class="aside-note error">{tablesError}</div>
                    <button
                        type="button"
                        class="btn btn-secondary btn-sm mx-2"
                        onclick={loadTables}
                    >
                        Retry
                    </button>
                {:else if !tables}
                    <div class="aside-note">Loading tables…</div>
                {:else if !filteredTables.length}
                    <div class="aside-note">
                        {tables.length ? 'No tables match.' : 'No tables.'}
                    </div>
                {:else if grouped}
                    {#each schemaGroups as group (group.schema)}
                        {@const open = isOpen(group.schema)}
                        <button
                            type="button"
                            class="schema-row"
                            class:open
                            aria-expanded={open}
                            onclick={() => toggleSchema(group.schema)}
                            title={`Schema ${group.schema}`}
                        >
                            <ChevronRight size={14} class="chev" />
                            <span class="schema-name">{group.schema}</span>
                            {#if group.schema === info.schema}
                                <span class="schema-current">current</span>
                            {/if}
                            <span class="schema-count"
                                >{group.tables.length}</span
                            >
                        </button>
                        {#if open}
                            {#each group.tables as t (`${t.schema ?? ''}.${t.name}`)}
                                {@render tableRow(t, true)}
                            {/each}
                        {/if}
                    {/each}
                {:else}
                    {#each filteredTables as t (`${t.schema ?? ''}.${t.name}`)}
                        {@render tableRow(t, false)}
                    {/each}
                {/if}
            </div>
        </aside>

        <main class="db-main" class:mobile-hidden={tab !== 'query'}>
            <div class="editor-box">
                <div class="editor-bar">
                    {#if aiReady}
                        <div class="seg mode-seg desktop-only" role="tablist">
                            <button
                                type="button"
                                role="tab"
                                aria-selected={mode === 'sql'}
                                class:active={mode === 'sql'}
                                onclick={() => (mode = 'sql')}
                            >
                                <Code size={13} />SQL
                            </button>
                            <button
                                type="button"
                                role="tab"
                                aria-selected={mode === 'ai'}
                                class:active={mode === 'ai'}
                                onclick={() => (mode = 'ai')}
                            >
                                <Sparkles size={13} />AI query
                            </button>
                        </div>
                    {:else}
                        <span class="editor-title">Query</span>
                    {/if}
                    <span class="editor-engine">{info.engineLabel}</span>
                    {#if mode === 'ai'}
                        <!-- the AI panel has its own controls -->
                    {:else if history.length}
                        <div class="history">
                            <button
                                type="button"
                                class="small-btn"
                                aria-label="Query history"
                                title="Query history"
                                aria-expanded={historyOpen}
                                onclick={() => (historyOpen = !historyOpen)}
                            >
                                <History size={13} />
                            </button>
                            {#if historyOpen}
                                <div class="history-menu">
                                    {#each history as entry, i (i)}
                                        <button
                                            type="button"
                                            onclick={() => pickHistory(entry)}
                                            title={entry}
                                        >
                                            {entry}
                                        </button>
                                    {/each}
                                </div>
                            {/if}
                        </div>
                    {/if}
                    {#if mode === 'sql'}
                        <button
                            type="button"
                            class="run-btn"
                            onclick={() => run()}
                            disabled={running || !sql.trim() || readOnly}
                        >
                            {#if running}
                                <LoaderCircle size={13} class="spin" />
                            {:else}
                                <Play size={13} />
                            {/if}
                            Run<span class="kbd desktop-only">{shortcut}</span>
                        </button>
                    {/if}
                </div>
                {#if aiReady && adapter.ai && aiAvailability}
                    <div class:hidden={mode !== 'ai'}>
                        <AiQueryPanel
                            ai={adapter.ai}
                            {info}
                            availability={aiAvailability}
                            {schemaText}
                            editorSql={() => sql}
                            view={aiView}
                            onRun={runFromAi}
                            onEdit={editFromAi}
                        />
                    </div>
                {/if}
                <textarea
                    class:hidden={mode !== 'sql'}
                    bind:this={editor}
                    bind:value={sql}
                    readonly={readOnly}
                    oninput={() => {
                        lastTyped = Date.now()
                        cancelConfirm()
                    }}
                    onkeydown={onEditorKey}
                    spellcheck={false}
                    autocomplete="off"
                    aria-label="SQL query"
                    placeholder="SELECT …"
                ></textarea>
            </div>

            {#if confirmSql}
                <div class="confirm-strip" role="alert">
                    <TriangleAlert size={16} />
                    <span
                        >{confirmMessage ??
                            'This statement changes data on a production database. Run it anyway?'}</span
                    >
                    <button
                        type="button"
                        class="strip-cancel"
                        onclick={cancelConfirm}
                    >
                        Cancel
                    </button>
                    <button
                        type="button"
                        class="strip-run"
                        onclick={() => run(true)}
                        disabled={running}
                    >
                        Run anyway
                    </button>
                </div>
            {/if}

            <div class="result-bar">
                <div class="seg">
                    <button
                        type="button"
                        class:active={view === 'results'}
                        onclick={() => (view = 'results')}
                    >
                        Results
                    </button>
                    <button
                        type="button"
                        class:active={view === 'structure'}
                        onclick={() => (view = 'structure')}
                    >
                        Structure
                    </button>
                </div>
                <span class="status">{statusText}</span>
                <button
                    type="button"
                    class="small-btn"
                    onclick={copyResults}
                    aria-label="Copy results"
                    title="Copy results"
                >
                    <Copy size={13} /><span class="desktop-only">Copy</span>
                </button>
                <button
                    type="button"
                    class="small-btn"
                    onclick={exportCsv}
                    title="Download results as CSV"
                >
                    <Download size={13} />CSV
                </button>
            </div>

            {#if view === 'results'}
                {#if result &&
                    result.kind !== 'error' &&
                    (result.message || result.cells_truncated)}
                    <div class="result-notes">
                        {#if result.message}
                            <p class="result-note" role="status">
                                <Info size={13} />{result.message}
                            </p>
                        {/if}
                        {#if result.cells_truncated}
                            <p class="result-note">
                                <Info size={13} />Some long values were
                                shortened
                            </p>
                        {/if}
                    </div>
                {/if}
                {#if result?.kind === 'error'}
                    <div class="msg-box error">
                        {result.message ?? 'Query failed.'}
                    </div>
                {:else if result?.kind === 'ok'}
                    <div class="msg-box ok">
                        <CircleCheck size={16} />
                        {`${result.rows_affected ?? 0} row${result.rows_affected === 1 ? '' : 's'} affected`}
                    </div>
                {:else if result?.kind === 'rows' && result.rows.length === 0}
                    <div class="empty">Query returned no rows.</div>
                {:else if result?.kind === 'rows'}
                    <div class="grid-scroll">
                        <table
                            class="grid"
                            style="--cols: {gridColumns.length}"
                        >
                            <colgroup>
                                <col class="num-col">
                                {#each gridColumns as _, i (i)}
                                    <col>
                                {/each}
                            </colgroup>
                            <thead>
                                <tr>
                                    <th class="num" scope="col">#</th>
                                    {#each gridColumns as c, i (i)}
                                        <th
                                            scope="col"
                                            title={c.data_type
                                                ? `${c.name} (${c.data_type})`
                                                : c.name}
                                        >
                                            <span class="col-name"
                                                >{c.name}</span
                                            >
                                            <span class="col-type"
                                                >{c.data_type}</span
                                            >
                                        </th>
                                    {/each}
                                </tr>
                            </thead>
                            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                            <tbody onclick={openCell} onkeydown={onGridKey}>
                                {#each result.rows as row, r (r)}
                                    <tr data-row={r}>
                                        <td
                                            class="num"
                                            title="Show the whole row"
                                        >
                                            {r + 1}
                                        </td>
                                        {#each row as v, i (i)}
                                            <td
                                                class="value"
                                                class:null={v === null}
                                                class:right={numericColumns[i]}
                                                class:selected={cell?.row ===
                                                    r && cell.column === i}
                                                data-col={i}
                                                title={v !== null &&
                                                v.length > 200
                                                    ? `${v.slice(0, 200)}… (click to see all)`
                                                    : (v ?? 'NULL')}
                                            >
                                                {v !== null && v.length > 1000
                                                    ? `${v.slice(0, 1000)}…`
                                                    : (v ?? 'NULL')}
                                            </td>
                                        {/each}
                                    </tr>
                                {/each}
                            </tbody>
                        </table>
                    </div>
                {:else if !running}
                    <div class="empty">
                        Write a query and press Run, or pick a table on the
                        left.
                    </div>
                {/if}
            {:else if structure && selected}
                <div class="structure-scroll">
                    <div class="structure-card">
                        <div class="structure-head">
                            <span class="structure-name"
                                >{structure.schema && info.engine !== 'Sqlite'
                                    ? `${structure.schema}.${structure.name}`
                                    : structure.name}</span
                            >
                            <span class="structure-meta">
                                {#if selected.row_estimate !== null}
                                    {info.local
                                        ? ''
                                        : '~'}{selected.row_estimate.toLocaleString()}
                                    rows ·
                                {/if}
                                {structure.columns.length}
                                {structure.columns.length === 1
                                    ? 'column'
                                    : 'columns'}
                            </span>
                        </div>
                        {#each structure.columns as c (c.name)}
                            <div class="structure-row">
                                <span class="s-name">{c.name}</span>
                                <span class="s-type">{c.data_type}</span>
                                {#if c.key}
                                    <span class="s-key">{c.key}</span>
                                {/if}
                                <span class="s-null"
                                    >{c.nullable
                                        ? 'null'
                                        : 'not null'}{c.default !== null
                                        ? ` · default ${c.default}`
                                        : ''}</span
                                >
                            </div>
                        {/each}
                    </div>
                </div>
            {:else if structureError}
                <div class="msg-box error">{structureError}</div>
            {:else if structureLoading}
                <div class="empty">Loading structure…</div>
            {:else}
                <div class="empty">
                    Pick a table on the left to see its columns.
                </div>
            {/if}
        </main>
    </div>
</div>

{#if cell && result?.kind === 'rows' && result.rows[cell.row]}
    {@const rows = result.rows}
    <CellDialog
        columns={result.columns}
        row={rows[cell.row] ?? []}
        rowNumber={cell.row + 1}
        rowCount={rows.length}
        column={cell.column}
        cellsTruncated={result.cells_truncated}
        onNavigate={(row, column) => (cell = { row, column })}
        onClose={() => (cell = null)}
    />
{/if}

{#snippet tableRow(t: DbTable, nested: boolean)}
    <button
        type="button"
        class="table-row"
        class:nested
        class:active={selected === t}
        onclick={() => openTable(t)}
        title={t.schema ? `${t.schema}.${t.name}` : t.name}
    >
        {#if t.kind === 'view'}
            <Eye size={14} />
        {:else}
            <Table size={14} />
        {/if}
        <span class="table-name">{t.name}</span>
        {#if t.row_estimate !== null}
            <span class="table-total">{formatCompact(t.row_estimate)}</span>
        {/if}
    </button>
{/snippet}

<Toaster />

<style lang="scss">
    .db-console {
        height: 100%;
        display: flex;
        flex-direction: column;
        background: var(--wg-bg);
        color: var(--wg-text);
        font-family: var(--wg-sans);
    }

    button {
        cursor: pointer;
        font-family: var(--wg-sans);
    }

    button:disabled {
        cursor: default;
        opacity: 0.6;
    }

    .db-header {
        display: flex;
        align-items: center;
        gap: 10px;
        height: 56px;
        padding: 0 12px;
        background: var(--wg-surface);
        border-bottom: 1px solid var(--wg-line);
        flex: none;
    }

    .icon-btn {
        display: grid;
        place-items: center;
        width: 38px;
        height: 38px;
        border-radius: 9px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        flex: none;

        &:hover {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }
    }

    .engine-tile {
        width: 38px;
        height: 38px;
        border-radius: 10px;
        display: grid;
        place-items: center;
        flex: none;
    }

    .head-text {
        min-width: 0;
        flex: 1;
    }

    .head-name,
    .head-sub {
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .head-name {
        font: 600 14px var(--wg-mono);
    }

    .head-sub {
        font: 400 11.5px var(--wg-mono);
        color: var(--wg-muted);
    }

    .pill {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        font: 600 11px var(--wg-sans);
        padding: 4px 9px;
        border-radius: 99px;
        flex: none;
        white-space: nowrap;

        &.warn {
            background: var(--wg-warn-soft);
            color: var(--wg-text);

            :global(svg) {
                color: var(--wg-warn);
            }
        }

        &.muted {
            background: var(--wg-surface2);
            color: var(--wg-muted);
        }
    }

    .close-btn {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 36px;
        padding: 0 12px;
        border-radius: 9px;
        border: 0;
        background: var(--wg-danger-soft);
        color: var(--wg-danger);
        font: 500 13px var(--wg-sans);
        flex: none;
    }

    .mobile-tabs {
        display: none;
        gap: 4px;
        padding: 6px 10px;
        background: var(--wg-surface);
        border-bottom: 1px solid var(--wg-line);
        flex: none;

        button {
            flex: 1;
            display: inline-flex;
            align-items: center;
            justify-content: center;
            gap: 6px;
            height: 34px;
            border-radius: 8px;
            border: 0;
            background: transparent;
            color: var(--wg-muted);
            font: 500 13px var(--wg-sans);

            &.active {
                background: var(--wg-surface2);
                color: var(--wg-text);
            }
        }
    }

    .db-body {
        flex: 1;
        min-height: 0;
        display: flex;
    }

    .db-aside {
        width: 260px;
        flex: none;
        display: flex;
        flex-direction: column;
        min-height: 0;
        background: var(--wg-surface);
        border-right: 1px solid var(--wg-line);
    }

    .aside-top {
        padding: 14px 12px 10px;
        display: flex;
        flex-direction: column;
        gap: 10px;
        flex: none;
    }

    .db-name-row {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 0 4px;
        min-width: 0;

        > :global(svg) {
            color: var(--wg-muted);
            flex: none;
        }
    }

    .db-name {
        font: 600 13px var(--wg-mono);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .db-select {
        flex: 0 1 auto;
        min-width: 0;
        max-width: 170px;
        height: 30px;
        padding: 0 6px;
        border-radius: 7px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-bg);
        color: var(--wg-text);
        font: 600 13px var(--wg-mono);
        text-overflow: ellipsis;
        cursor: pointer;
    }

    .db-name-row :global(.spin) {
        animation: spin 0.9s linear infinite;
        color: var(--wg-muted);
        flex: none;
    }

    .schema-row {
        display: flex;
        align-items: center;
        gap: 6px;
        width: 100%;
        min-height: 32px;
        margin-top: 4px;
        padding: 0 8px 0 6px;
        border-radius: 8px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        text-align: left;
        font: 600 11.5px var(--wg-sans);
        letter-spacing: 0.02em;
        text-transform: uppercase;
        flex: none;

        :global(.chev) {
            flex: none;
            transition: transform 0.15s;
        }

        &.open :global(.chev) {
            transform: rotate(90deg);
        }

        &:hover {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }
    }

    .schema-name {
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        font-family: var(--wg-mono);
        text-transform: none;
        letter-spacing: 0;
        font-size: 12.5px;
    }

    .schema-current {
        font: 500 10px var(--wg-sans);
        text-transform: none;
        letter-spacing: 0;
        padding: 1px 6px;
        border-radius: 99px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
        flex: none;
    }

    .schema-count {
        margin-left: auto;
        font: 400 11px var(--wg-mono);
        flex: none;
    }

    .hidden {
        display: none !important;
    }

    .db-schema {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        white-space: nowrap;
    }

    .spacer {
        flex: 1;
    }

    .table-count {
        font: 400 12px var(--wg-sans);
        color: var(--wg-muted);
        white-space: nowrap;
    }

    .filter {
        position: relative;
        display: flex;
        align-items: center;
        margin: 0;

        :global(svg) {
            position: absolute;
            left: 10px;
            color: var(--wg-muted);
            pointer-events: none;
        }

        input {
            width: 100%;
            height: 36px;
            padding: 0 10px 0 32px;
            border-radius: 9px;
            border: 1px solid var(--wg-line-strong);
            background: var(--wg-bg);
            color: var(--wg-text);
            font: 400 14px var(--wg-sans);
            outline: none;

            &:focus {
                border-color: var(--wg-accent);
                box-shadow: 0 0 0 3px var(--wg-accent-soft);
            }
        }
    }

    .table-list {
        flex: 1;
        min-height: 0;
        overflow: auto;
        padding: 0 8px 12px;
        display: flex;
        flex-direction: column;
        gap: 1px;
    }

    .aside-note {
        padding: 16px 10px;
        font-size: 13px;
        color: var(--wg-muted);

        &.error {
            color: var(--wg-danger);
            word-break: break-word;
        }
    }

    .table-row {
        display: flex;
        align-items: center;
        gap: 10px;
        width: 100%;
        min-height: 36px;
        padding: 0 10px;
        border-radius: 8px;
        border: 0;
        background: transparent;
        color: var(--wg-text);
        text-align: left;
        font: 400 13px var(--wg-mono);
        flex: none;

        > :global(svg) {
            opacity: 0.7;
            flex: none;
        }

        &:hover {
            background: var(--wg-surface2);
        }

        &.active {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
            font-weight: 600;
        }

        &.nested {
            padding-left: 26px;
        }
    }

    .table-name {
        flex: 1;
        min-width: 0;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .table-total {
        font: 400 11px var(--wg-mono);
        color: var(--wg-muted);
        flex: none;
    }

    .db-main {
        flex: 1;
        min-width: 0;
        min-height: 0;
        display: flex;
        flex-direction: column;
        background: var(--wg-bg);
    }

    .editor-box {
        display: flex;
        flex-direction: column;
        background: var(--wg-surface);
        border-bottom: 1px solid var(--wg-line);
        flex: none;

        textarea {
            display: block;
            height: clamp(110px, 22vh, 180px);
            margin: 0 12px 12px;
            padding: 12px 14px;
            border-radius: 10px;
            border: 1px solid var(--wg-line);
            background: var(--wg-bg);
            color: var(--wg-text);
            font: 400 13.5px/1.6 var(--wg-mono);
            outline: none;
            resize: vertical;

            &:focus {
                border-color: var(--wg-accent);
                box-shadow: 0 0 0 3px var(--wg-accent-soft);
            }
        }
    }

    .editor-bar {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 8px 12px 8px 16px;
    }

    .editor-title {
        font: 600 13px var(--wg-sans);
    }

    .editor-engine {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        flex: 1;
        min-width: 0;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .run-btn {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        height: 34px;
        padding: 0 12px;
        border-radius: 8px;
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        font: 600 13px var(--wg-sans);
        flex: none;

        .kbd {
            font: 500 11px var(--wg-mono);
            opacity: 0.75;
        }

        :global(.spin) {
            animation: spin 0.9s linear infinite;
        }
    }

    @keyframes spin {
        to {
            transform: rotate(360deg);
        }
    }

    .history {
        position: relative;
        flex: none;
    }

    .history-menu {
        position: absolute;
        right: 0;
        top: calc(100% + 6px);
        z-index: 5;
        width: min(420px, calc(100vw - 32px));
        max-height: 320px;
        overflow: auto;
        padding: 4px;
        border-radius: 10px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        box-shadow: var(--wg-shadow);

        button {
            display: block;
            width: 100%;
            padding: 7px 10px;
            border: 0;
            border-radius: 7px;
            background: transparent;
            color: var(--wg-text);
            text-align: left;
            font: 400 12.5px var(--wg-mono);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;

            &:hover {
                background: var(--wg-surface2);
            }
        }
    }

    .confirm-strip {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 10px 14px;
        background: var(--wg-warn-soft);
        border-bottom: 1px solid var(--wg-line);
        flex-wrap: wrap;
        flex: none;

        > :global(svg) {
            color: var(--wg-warn);
            flex: none;
        }

        span {
            flex: 1 1 220px;
            font: 500 13px/1.4 var(--wg-sans);
        }
    }

    .strip-cancel,
    .strip-run {
        height: 32px;
        padding: 0 12px;
        border-radius: 8px;
        font: 500 13px var(--wg-sans);
    }

    .strip-cancel {
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
    }

    .strip-run {
        border: 0;
        background: var(--wg-danger);
        color: #fff;
        font-weight: 600;
    }

    .result-bar {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 8px 12px;
        border-bottom: 1px solid var(--wg-line);
        background: var(--wg-surface);
        flex: none;
    }

    .mode-seg {
        button {
            gap: 5px;
        }
    }

    .seg {
        display: flex;
        gap: 2px;
        padding: 3px;
        background: var(--wg-surface2);
        border-radius: 9px;
        flex: none;

        button {
            display: inline-flex;
            align-items: center;
            height: 28px;
            padding: 0 10px;
            border-radius: 7px;
            border: 0;
            background: transparent;
            color: var(--wg-muted);
            font: 500 12px var(--wg-sans);

            &.active {
                background: var(--wg-surface);
                color: var(--wg-text);
                box-shadow:
                    0 1px 2px rgba(0, 0, 0, 0.08),
                    0 0 0 1px var(--wg-line);
            }
        }
    }

    .status {
        flex: 1;
        min-width: 0;
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .small-btn {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 30px;
        padding: 0 10px;
        border-radius: 7px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 500 12px var(--wg-sans);
        flex: none;

        &:hover {
            background: var(--wg-surface2);
        }
    }

    .msg-box {
        margin: 14px;
        padding: 12px 14px;
        border-radius: 10px;
        font: 500 13px/1.5 var(--wg-mono);

        &.error {
            background: var(--wg-danger-soft);
            color: var(--wg-danger);
            white-space: pre-wrap;
            word-break: break-word;
        }

        &.ok {
            background: color-mix(in oklch, var(--wg-ok) 14%, transparent);
            color: var(--wg-text);
            display: flex;
            align-items: center;
            gap: 8px;

            :global(svg) {
                color: var(--wg-ok);
                flex: none;
            }
        }
    }

    .result-notes {
        flex: none;
        display: flex;
        flex-direction: column;
        gap: 2px;
        padding: 6px 14px;
        border-bottom: 1px solid var(--wg-line);
        background: var(--wg-surface);
    }

    .result-note {
        margin: 0;
        display: flex;
        align-items: flex-start;
        gap: 6px;
        color: var(--wg-muted);
        font-size: 12px;
        line-height: 1.5;

        :global(svg) {
            flex: none;
            margin-top: 3px;
        }
    }

    .empty {
        padding: 32px;
        text-align: center;
        color: var(--wg-muted);
        font-size: 14px;
    }

    .grid-scroll {
        flex: 1;
        min-height: 0;
        overflow: auto;
        background: var(--wg-surface);
    }

    .grid {
        --col-w: 150px;
        table-layout: fixed;
        border-collapse: separate;
        border-spacing: 0;
        width: 100%;
        min-width: calc(44px + var(--cols) * var(--col-w));

        .num-col {
            width: 44px;
        }

        th,
        td {
            padding: 8px 12px;
            border-bottom: 1px solid var(--wg-line);
            border-right: 1px solid var(--wg-line);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
            text-align: left;
            vertical-align: baseline;
        }

        th {
            position: sticky;
            top: 0;
            z-index: 1;
            padding: 9px 12px;
            background: var(--wg-surface2);
            border-bottom-color: var(--wg-line-strong);
            font-weight: normal;
        }

        tbody tr:hover td {
            background: var(--wg-surface2);
        }

        .num {
            padding: 8px 10px;
            font: 400 12px var(--wg-mono);
            color: var(--wg-muted);
            text-align: right;
        }

        th.num {
            padding: 9px 10px;
            font: 500 11px var(--wg-mono);
        }
    }

    .col-name {
        font: 600 12.5px var(--wg-mono);
        margin-right: 6px;
    }

    .col-type {
        font: 400 11px var(--wg-mono);
        color: var(--wg-muted);
    }

    .grid tbody td {
        cursor: pointer;
    }

    .grid td.value.selected {
        box-shadow: inset 0 0 0 2px var(--wg-accent);
    }

    .value {
        font: 400 13px var(--wg-mono);

        &.right {
            text-align: right;
        }

        &.null {
            font-style: italic;
            color: var(--wg-muted);
        }
    }

    .structure-scroll {
        flex: 1;
        min-height: 0;
        overflow: auto;
        padding: 14px;
    }

    .structure-card {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: 12px;
        overflow: hidden;
        max-width: 720px;
    }

    .structure-head {
        display: flex;
        flex-wrap: wrap;
        align-items: baseline;
        gap: 4px 10px;
        padding: 12px 14px;
        border-bottom: 1px solid var(--wg-line);
    }

    .structure-name {
        font: 600 14px var(--wg-mono);
        word-break: break-all;
    }

    .structure-meta {
        font-size: 12px;
        color: var(--wg-muted);
    }

    .structure-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 4px 12px;
        padding: 10px 14px;
        border-bottom: 1px solid var(--wg-line);

        &:last-child {
            border-bottom: 0;
        }
    }

    .s-name {
        flex: 1 1 140px;
        min-width: 0;
        font: 500 13px var(--wg-mono);
        word-break: break-all;
    }

    .s-type {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
    }

    .s-key {
        font: 600 10px var(--wg-mono);
        padding: 2px 6px;
        border-radius: 5px;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
    }

    .s-null {
        font: 400 11.5px var(--wg-mono);
        color: var(--wg-muted);
        min-width: 0;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        max-width: 100%;
    }

    @media (max-width: 860px) {
        .mobile-tabs {
            display: flex;
        }

        .db-aside {
            flex: 1;
            width: auto;
            border-right: 0;
        }

        .mobile-hidden {
            display: none;
        }

        .desktop-only {
            display: none;
        }

        .grid {
            --col-w: 130px;
        }

        .pill.muted {
            display: none;
        }
    }

    /* Phones: keep the database name readable; the icon + tooltip still flag production */
    @media (max-width: 480px) {
        /* visually hidden, still read by screen readers */
        .pill-label {
            position: absolute;
            width: 1px;
            height: 1px;
            overflow: hidden;
            clip: rect(0 0 0 0);
            white-space: nowrap;
        }
    }
</style>
