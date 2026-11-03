<script lang="ts">
    import { createVirtualizer } from '@tanstack/svelte-virtual'
    import { onDestroy, onMount, untrack } from 'svelte'
    import { columnName, type ParsedSheet, parseWorkbook } from './sheet'

    interface Props {
        bytes: Uint8Array
        onError: (message: string) => void
    }

    let { bytes, onError }: Props = $props()

    const ROW_HEIGHT = 28
    const HEADER_HEIGHT = 26

    let sheets = $state.raw<ParsedSheet[] | null>(null)
    let active = $state(0)
    let selected = $state<{ r: number; c: number } | null>(null)
    let scrollEl = $state<HTMLDivElement>()
    const abort = new AbortController()

    onMount(async () => {
        try {
            const parsed = await parseWorkbook(bytes, abort.signal)
            active = Math.max(
                0,
                parsed.findIndex(s => !s.hidden),
            )
            sheets = parsed
        } catch (e) {
            if (!abort.signal.aborted) {
                const message = e instanceof Error ? e.message : String(e)
                onError(`Couldn't read this spreadsheet: ${message}`)
            }
        }
    })

    onDestroy(() => abort.abort())

    const sheet = $derived(sheets?.[active] ?? null)

    /** Column widths from the text in the first rows */
    const widths = $derived.by(() => {
        const s = sheet
        if (!s) {
            return []
        }
        const longest = new Array<number>(s.cols).fill(0)
        for (const row of s.rows.slice(0, 300)) {
            for (let c = 0; c < row.length; c++) {
                const len = row[c]?.length ?? 0
                if (len > (longest[c] ?? 0)) {
                    longest[c] = len
                }
            }
        }
        return longest.map(len =>
            Math.round(Math.min(280, Math.max(56, len * 7.2 + 18))),
        )
    })
    const rowHeaderWidth = $derived(
        Math.max(36, String(sheet?.rows.length ?? 0).length * 8 + 18),
    )
    const totalWidth = $derived(
        rowHeaderWidth + widths.reduce((a, b) => a + b, 0),
    )
    const numericRows = $derived(
        sheet?.numeric.map(cols => (cols ? new Set(cols) : null)) ?? [],
    )

    const virtualizer = createVirtualizer<HTMLDivElement, HTMLDivElement>({
        count: 0,
        getScrollElement: () => scrollEl ?? null,
        estimateSize: () => ROW_HEIGHT,
        overscan: 10,
    })
    const rows = $derived($virtualizer.getVirtualItems())

    $effect(() => {
        const count = sheet?.rows.length ?? 0
        void scrollEl
        untrack(() => {
            $virtualizer.setOptions({ count })
            scrollEl?.scrollTo({ top: 0, left: 0 })
        })
    })

    function selectSheet(i: number) {
        active = i
        selected = null
    }

    const selectedText = $derived(
        selected && sheet ? (sheet.rows[selected.r]?.[selected.c] ?? '') : '',
    )
    const truncationNotice = $derived.by(() => {
        if (!sheet) {
            return ''
        }
        const parts = []
        if (sheet.totalRows > sheet.rows.length) {
            parts.push(
                `the first ${sheet.rows.length.toLocaleString()} of ${sheet.totalRows.toLocaleString()} rows`,
            )
        }
        if (sheet.totalCols > sheet.cols) {
            parts.push(`the first ${sheet.cols} of ${sheet.totalCols} columns`)
        }
        return `Showing ${parts.join(' and ')}.`
    })
    const truncated = $derived(
        sheet !== null &&
            (sheet.totalRows > sheet.rows.length ||
                sheet.totalCols > sheet.cols),
    )
</script>

<div class="sheet-viewer">
    {#if !sheets}
        <div class="loading">Reading spreadsheet…</div>
    {:else if sheet}
        {#if truncated}
            <div class="notice">
                {truncationNotice}
                Download the file to see all of it.
            </div>
        {/if}
        <div class="grid-scroll" bind:this={scrollEl}>
            {#if sheet.rows.length === 0}
                <div class="loading">This sheet is empty</div>
            {:else}
                <div
                    class="grid"
                    style:width="{totalWidth}px"
                    style:height="{HEADER_HEIGHT +
                        $virtualizer.getTotalSize()}px"
                >
                    <div
                        class="sheet-row head"
                        style:height="{HEADER_HEIGHT}px"
                        style:width="{totalWidth}px"
                    >
                        <div
                            class="corner"
                            style:width="{rowHeaderWidth}px"
                        ></div>
                        {#each widths as width, c (c)}
                            <div
                                class="col-head"
                                class:sel={selected?.c === c}
                                style:width="{width}px"
                            >
                                {columnName(c)}
                            </div>
                        {/each}
                    </div>
                    {#each rows as item (item.key)}
                        {@const r = item.index}
                        {@const cells = sheet.rows[r] ?? []}
                        {@const nums = numericRows[r]}
                        <div
                            class="sheet-row"
                            style:height="{ROW_HEIGHT}px"
                            style:width="{totalWidth}px"
                            style:transform="translateY({HEADER_HEIGHT +
                                item.start}px)"
                        >
                            <div
                                class="row-head"
                                class:sel={selected?.r === r}
                                style:width="{rowHeaderWidth}px"
                            >
                                {r + 1}
                            </div>
                            {#each widths as width, c (c)}
                                <button
                                    type="button"
                                    class="cell"
                                    class:num={nums?.has(c)}
                                    class:sel={selected?.r === r &&
                                        selected?.c === c}
                                    style:width="{width}px"
                                    onclick={() => (selected = { r, c })}
                                >
                                    {cells[c] ?? ''}
                                </button>
                            {/each}
                        </div>
                    {/each}
                </div>
            {/if}
        </div>
        {#if selected}
            <div class="cell-bar">
                <span class="ref"
                    >{columnName(selected.c)}{selected.r + 1}</span
                >
                <span class="value">{selectedText}</span>
            </div>
        {/if}
        {#if sheets.length > 1}
            <div class="tabs" role="tablist">
                {#each sheets as s, i (i)}
                    <button
                        type="button"
                        role="tab"
                        class="tab"
                        class:active={i === active}
                        class:hidden-sheet={s.hidden}
                        aria-selected={i === active}
                        title={s.hidden ? `${s.name} (hidden sheet)` : s.name}
                        onclick={() => selectSheet(i)}
                    >
                        {s.name}
                    </button>
                {/each}
            </div>
        {/if}
    {:else}
        <div class="loading">This workbook has no sheets</div>
    {/if}
</div>

<style lang="scss">
    .sheet-viewer {
        flex: 1;
        min-height: 0;
        display: flex;
        flex-direction: column;
        background: var(--wg-bg);
    }

    .loading {
        flex: 1;
        display: grid;
        place-items: center;
        padding: 24px;
        color: var(--wg-muted);
        font-size: 13px;
    }

    .notice {
        padding: 6px 12px;
        font-size: 12px;
        color: var(--wg-muted);
        background: var(--wg-warn-soft);
        border-bottom: 1px solid var(--wg-line);
    }

    .grid-scroll {
        flex: 1;
        min-height: 0;
        overflow: auto;
        overscroll-behavior: contain;
        background: var(--wg-surface);
    }

    .grid {
        position: relative;
        font: 400 12.5px var(--wg-sans);
        font-variant-numeric: tabular-nums;
    }

    /* not `.row`: Bootstrap's grid class would add gutters */
    .sheet-row {
        display: flex;
        position: absolute;
        top: 0;
        left: 0;

        &.head {
            position: sticky;
            z-index: 2;
            background: var(--wg-surface2);
        }
    }

    .corner,
    .col-head,
    .row-head {
        flex: none;
        box-sizing: border-box;
        display: flex;
        align-items: center;
        justify-content: center;
        color: var(--wg-muted);
        font-size: 11px;
        background: var(--wg-surface2);
        border-right: 1px solid var(--wg-line);
        border-bottom: 1px solid var(--wg-line);

    }

    .col-head.sel,
    .row-head.sel {
        color: var(--wg-accent-strong);
        background: var(--wg-accent-soft);
    }

    .corner,
    .row-head {
        position: sticky;
        left: 0;
        z-index: 1;
    }

    .corner {
        z-index: 3;
    }

    .cell {
        flex: none;
        box-sizing: border-box;
        height: 100%;
        margin: 0;
        padding: 0 6px;
        border: 0;
        border-right: 1px solid var(--wg-line);
        border-bottom: 1px solid var(--wg-line);
        border-radius: 0;
        background: var(--wg-surface);
        color: var(--wg-text);
        font: inherit;
        text-align: left;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
        cursor: default;

        &.num {
            text-align: right;
        }

        &.sel {
            outline: 2px solid var(--wg-accent);
            outline-offset: -2px;
        }
    }

    .cell-bar {
        display: flex;
        gap: 10px;
        align-items: baseline;
        padding: 6px 12px;
        max-height: 30%;
        overflow: auto;
        border-top: 1px solid var(--wg-line);
        background: var(--wg-surface);
        font-size: 12.5px;

        .ref {
            flex: none;
            font: 600 12px var(--wg-mono);
            color: var(--wg-muted);
        }

        .value {
            white-space: pre-wrap;
            word-break: break-word;
            user-select: text;
        }
    }

    .tabs {
        display: flex;
        gap: 2px;
        padding: 4px 6px;
        overflow-x: auto;
        border-top: 1px solid var(--wg-line);
        background: var(--wg-surface);
    }

    .tab {
        flex: none;
        max-width: 180px;
        height: 28px;
        padding: 0 12px;
        border: 0;
        border-radius: 6px;
        background: transparent;
        color: var(--wg-muted);
        font: 500 12px var(--wg-sans);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
        cursor: pointer;

        &.hidden-sheet {
            font-style: italic;
        }

        &.active {
            background: var(--wg-accent-soft);
            color: var(--wg-accent-strong);
        }
    }
</style>
