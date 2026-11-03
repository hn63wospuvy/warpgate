<script lang="ts">
    import {
        ChevronLeft,
        ChevronRight,
        Copy,
        Info,
        WrapText,
        X,
    } from '@lucide/svelte'
    import { showToast } from 'common/ui/toast'
    import { onMount } from 'svelte'
    import type { DbResultColumn } from './types'

    interface Props {
        columns: DbResultColumn[]
        row: (string | null)[]
        /** 1-based, as shown in the grid */
        rowNumber: number
        rowCount: number
        /** Column to show; `null` shows the whole row */
        column: number | null
        /** The server cut some long values of this result */
        cellsTruncated: boolean
        onNavigate: (row: number, column: number | null) => void
        onClose: () => void
    }

    const {
        columns,
        row,
        rowNumber,
        rowCount,
        column,
        cellsTruncated,
        onNavigate,
        onClose,
    }: Props = $props()

    let pretty = $state(true)
    let wrap = $state(true)
    let panel: HTMLDivElement | undefined = $state()

    const value = $derived(column === null ? null : (row[column] ?? null))
    const meta = $derived(column === null ? null : columns[column])

    // JSON objects / arrays (json, jsonb, JSON-in-text) are shown indented
    const json = $derived.by(() => {
        const text = value?.trim()
        if (!text || !/^[[{]/.test(text)) {
            return null
        }
        try {
            return JSON.stringify(JSON.parse(text), null, 2)
        } catch {
            return null
        }
    })
    const shown = $derived(pretty && json !== null ? json : value)
    const maybeCut = $derived(cellsTruncated && !!value?.endsWith('…'))

    function describe(text: string | null): string {
        if (text === null) {
            return 'NULL'
        }
        const chars = [...text].length
        const lines = text.split('\n').length
        return `${chars.toLocaleString()} ${chars === 1 ? 'character' : 'characters'}${lines > 1 ? ` · ${lines.toLocaleString()} lines` : ''}`
    }

    async function copy(text: string | null) {
        try {
            await navigator.clipboard.writeText(text ?? 'NULL')
            showToast('Copied')
        } catch {
            showToast("Couldn't access the clipboard")
        }
    }

    function onKey(e: KeyboardEvent) {
        if (e.key === 'Escape') {
            e.preventDefault()
            onClose()
            return
        }
        if ((e.target as Element | null)?.closest?.('input, textarea')) {
            return
        }
        if (e.key === 'ArrowUp' && rowNumber > 1) {
            e.preventDefault()
            onNavigate(rowNumber - 2, column)
        } else if (e.key === 'ArrowDown' && rowNumber < rowCount) {
            e.preventDefault()
            onNavigate(rowNumber, column)
        } else if (column !== null && e.key === 'ArrowLeft' && column > 0) {
            e.preventDefault()
            onNavigate(rowNumber - 1, column - 1)
        } else if (
            column !== null &&
            e.key === 'ArrowRight' &&
            column < columns.length - 1
        ) {
            e.preventDefault()
            onNavigate(rowNumber - 1, column + 1)
        }
    }

    onMount(() => {
        panel?.focus()
    })
</script>

<svelte:window onkeydown={onKey} />

<div class="backdrop" onclick={onClose} aria-hidden="true"></div>
<div
    class="cell-dialog"
    role="dialog"
    aria-modal="true"
    aria-label={meta ? `Value of ${meta.name}` : `Row ${rowNumber}`}
    tabindex="-1"
    bind:this={panel}
>
    <header>
        <div class="title">
            {#if meta}
                <span class="col-name">{meta.name}</span>
                {#if meta.data_type}
                    <span class="col-type">{meta.data_type}</span>
                {/if}
            {:else}
                <span class="col-name">Row {rowNumber}</span>
            {/if}
        </div>
        <div class="nav">
            <button
                type="button"
                class="icon-btn"
                aria-label="Previous row"
                title="Previous row (↑)"
                disabled={rowNumber <= 1}
                onclick={() => onNavigate(rowNumber - 2, column)}
            >
                <ChevronLeft size={16} />
            </button>
            <span class="row-pos">Row {rowNumber} / {rowCount}</span>
            <button
                type="button"
                class="icon-btn"
                aria-label="Next row"
                title="Next row (↓)"
                disabled={rowNumber >= rowCount}
                onclick={() => onNavigate(rowNumber, column)}
            >
                <ChevronRight size={16} />
            </button>
        </div>
        <button
            type="button"
            class="icon-btn"
            aria-label="Close"
            title="Close (Esc)"
            onclick={onClose}
        >
            <X size={16} />
        </button>
    </header>

    <div class="tabs" role="tablist">
        <button
            type="button"
            role="tab"
            aria-selected={column !== null}
            class:active={column !== null}
            disabled={!columns.length}
            onclick={() => onNavigate(rowNumber - 1, column ?? 0)}
        >
            Value
        </button>
        <button
            type="button"
            role="tab"
            aria-selected={column === null}
            class:active={column === null}
            onclick={() => onNavigate(rowNumber - 1, null)}
        >
            Whole row
        </button>
        <span class="spacer"></span>
        {#if column !== null}
            {#if json !== null}
                <button
                    type="button"
                    class="chip"
                    class:on={pretty}
                    aria-pressed={pretty}
                    onclick={() => (pretty = !pretty)}
                >
                    {'{ }'}
                    Format JSON
                </button>
            {/if}
            <button
                type="button"
                class="chip"
                class:on={wrap}
                aria-pressed={wrap}
                title="Wrap long lines"
                onclick={() => (wrap = !wrap)}
            >
                <WrapText size={13} />Wrap
            </button>
        {/if}
    </div>

    {#if column !== null}
        <div class="body">
            {#if value === null}
                <div class="null">NULL</div>
            {:else if value === ''}
                <div class="null">(empty string)</div>
            {:else}
                <pre class="value" class:nowrap={!wrap}>{shown}</pre>
            {/if}
        </div>
        <footer>
            <span class="stat">{describe(value)}</span>
            {#if maybeCut}
                <span class="cut">
                    <Info size={13} />Shortened by the server (values over 64
                    KiB are cut)
                </span>
            {/if}
            <span class="spacer"></span>
            <button
                type="button"
                class="copy-btn"
                onclick={() => copy(shown)}
                disabled={value === null}
            >
                <Copy size={13} />Copy
            </button>
        </footer>
    {:else}
        <div class="body row-list">
            {#each columns as c, i (i)}
                <button
                    type="button"
                    class="row-item"
                    onclick={() => onNavigate(rowNumber - 1, i)}
                    title="Show the full value"
                >
                    <span class="ri-name">
                        {c.name}
                        {#if c.data_type}
                            <span class="ri-type">{c.data_type}</span>
                        {/if}
                    </span>
                    <span class="ri-value" class:is-null={row[i] === null}
                        >{row[i] ?? 'NULL'}</span
                    >
                </button>
            {/each}
        </div>
        <footer>
            <span class="stat"
                >{columns.length}
                {columns.length === 1 ? 'column' : 'columns'}</span
            >
            <span class="spacer"></span>
            <button
                type="button"
                class="copy-btn"
                onclick={() => {
                    const out: Record<string, string | null> = {}
                    columns.forEach((c, i) => {
                        out[c.name] = row[i] ?? null
                    })
                    void copy(JSON.stringify(out, null, 2))
                }}
            >
                <Copy size={13} />Copy as JSON
            </button>
        </footer>
    {/if}
</div>

<style lang="scss">
    .backdrop {
        position: fixed;
        inset: 0;
        z-index: 40;
        background: rgb(0 0 0 / 0.35);
    }

    .cell-dialog {
        position: fixed;
        z-index: 41;
        top: 50%;
        left: 50%;
        transform: translate(-50%, -50%);
        width: min(760px, calc(100vw - 32px));
        max-height: min(80vh, 720px);
        display: flex;
        flex-direction: column;
        background: var(--wg-surface);
        color: var(--wg-text);
        border: 1px solid var(--wg-line-strong);
        border-radius: 14px;
        box-shadow: var(--wg-shadow);
        outline: none;
        overflow: hidden;
    }

    button {
        cursor: pointer;
        font-family: var(--wg-sans);

        &:disabled {
            cursor: default;
            opacity: 0.45;
        }
    }

    header {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 10px 10px 16px;
        border-bottom: 1px solid var(--wg-line);
        flex: none;
    }

    .title {
        flex: 1;
        min-width: 0;
        display: flex;
        align-items: baseline;
        gap: 8px;
        overflow: hidden;
    }

    .col-name {
        font: 600 14px var(--wg-mono);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .col-type {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        white-space: nowrap;
    }

    .nav {
        display: flex;
        align-items: center;
        gap: 2px;
        flex: none;
    }

    .row-pos {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
        white-space: nowrap;
        padding: 0 2px;
    }

    .icon-btn {
        display: grid;
        place-items: center;
        width: 32px;
        height: 32px;
        border-radius: 8px;
        border: 0;
        background: transparent;
        color: var(--wg-muted);
        flex: none;

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
            color: var(--wg-text);
        }
    }

    .tabs {
        display: flex;
        align-items: center;
        gap: 4px;
        padding: 8px 12px;
        border-bottom: 1px solid var(--wg-line);
        flex: none;

        > button[role='tab'] {
            height: 30px;
            padding: 0 10px;
            border-radius: 7px;
            border: 0;
            background: transparent;
            color: var(--wg-muted);
            font: 500 12.5px var(--wg-sans);

            &.active {
                background: var(--wg-surface2);
                color: var(--wg-text);
            }
        }
    }

    .spacer {
        flex: 1;
    }

    .chip {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        height: 28px;
        padding: 0 9px;
        border-radius: 7px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-muted);
        font: 500 12px var(--wg-sans);
        white-space: nowrap;

        &.on {
            border-color: var(--wg-accent);
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }
    }

    .body {
        flex: 1;
        min-height: 120px;
        overflow: auto;
        background: var(--wg-bg);
    }

    .value {
        margin: 0;
        padding: 14px 16px;
        font: 400 13px/1.6 var(--wg-mono);
        white-space: pre-wrap;
        word-break: break-word;
        color: var(--wg-text);
        user-select: text;

        &.nowrap {
            white-space: pre;
            word-break: normal;
        }
    }

    .null {
        padding: 14px 16px;
        font: italic 400 13px var(--wg-mono);
        color: var(--wg-muted);
    }

    .row-list {
        padding: 6px;
        display: flex;
        flex-direction: column;
        gap: 2px;
    }

    .row-item {
        display: grid;
        grid-template-columns: minmax(110px, 32%) 1fr;
        gap: 12px;
        align-items: baseline;
        width: 100%;
        padding: 8px 10px;
        border: 0;
        border-radius: 8px;
        background: transparent;
        color: var(--wg-text);
        text-align: left;

        &:hover {
            background: var(--wg-surface2);
        }
    }

    .ri-name {
        font: 600 12.5px var(--wg-mono);
        word-break: break-all;
    }

    .ri-type {
        display: block;
        font: 400 11px var(--wg-mono);
        color: var(--wg-muted);
    }

    .ri-value {
        font: 400 12.5px/1.5 var(--wg-mono);
        white-space: pre-wrap;
        word-break: break-word;
        display: -webkit-box;
        -webkit-line-clamp: 4;
        line-clamp: 4;
        -webkit-box-orient: vertical;
        overflow: hidden;

        &.is-null {
            font-style: italic;
            color: var(--wg-muted);
        }
    }

    footer {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px 12px;
        padding: 10px 12px 10px 16px;
        border-top: 1px solid var(--wg-line);
        flex: none;
    }

    .stat {
        font: 400 12px var(--wg-mono);
        color: var(--wg-muted);
    }

    .cut {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        font-size: 12px;
        color: var(--wg-warn);
    }

    .copy-btn {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 32px;
        padding: 0 12px;
        border-radius: 8px;
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        font: 600 12.5px var(--wg-sans);
    }

    /* Phones: a bottom sheet */
    @media (max-width: 600px) {
        .cell-dialog {
            top: auto;
            bottom: 0;
            left: 0;
            transform: none;
            width: 100%;
            max-height: 85vh;
            border-radius: 16px 16px 0 0;
            border-bottom: 0;
            padding-bottom: env(safe-area-inset-bottom);
        }

        .row-pos {
            display: none;
        }

        .row-item {
            grid-template-columns: 1fr;
            gap: 2px;
        }
    }
</style>
