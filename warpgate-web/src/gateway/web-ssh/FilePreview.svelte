<script lang="ts">
    import {
        ArrowLeft,
        CircleAlert,
        Database,
        Download,
        FileMusic,
        Table,
        Table2,
    } from '@lucide/svelte'
    import {
        openSqliteViewer,
        type SqliteTableSummary,
        summarizeSqlite,
    } from 'common/db/openSqliteViewer'
    import { showToast } from 'common/ui/toast'
    import type { SftpClient, SftpEntry } from 'gateway/lib/sftp'
    import { onDestroy } from 'svelte'
    import {
        formatModified,
        formatSize,
        PREVIEW_KIND_LABELS,
        PREVIEW_LIMITS,
        previewKind,
    } from './format'
    import DocxViewer from './preview/DocxViewer.svelte'
    import PdfViewer from './preview/PdfViewer.svelte'
    import SheetViewer from './preview/SheetViewer.svelte'

    interface Props {
        client: SftpClient
        entry: SftpEntry
        path: string
        onClose: () => void
        onDownload: () => void
    }

    let { client, entry, path, onClose, onDownload }: Props = $props()

    type State =
        | { state: 'loading' }
        | { state: 'too-large'; limit: number }
        | { state: 'error'; message: string }
        | { state: 'binary' }
        | { state: 'text'; text: string }
        | { state: 'image'; url: string }
        | { state: 'media'; kind: 'video' | 'audio'; url: string }
        | { state: 'pdf'; url: string }
        | { state: 'docx'; bytes: Uint8Array }
        | { state: 'sheet'; bytes: Uint8Array }
        | {
              state: 'sqlite'
              bytes: Uint8Array
              tables: SqliteTableSummary[] | null
              summaryError: string | null
          }

    const kind = $derived(previewKind(entry.name))
    let view: State = $state({ state: 'loading' })
    let opening = $state(false)
    let abort: AbortController | null = null
    function svgDataUrl(bytes: Uint8Array): string {
        let binary = ''
        for (let i = 0; i < bytes.length; i += 0x8000) {
            binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000))
        }
        return `data:image/svg+xml;base64,${btoa(binary)}`
    }

    function errorText(e: unknown): string {
        return e instanceof Error ? e.message : String(e)
    }

    function looksBinary(bytes: Uint8Array): boolean {
        const n = Math.min(bytes.length, 8000)
        for (let i = 0; i < n; i++) {
            if (bytes[i] === 0) {
                return true
            }
        }
        return false
    }

    async function load(): Promise<void> {
        abort?.abort()
        const controller = new AbortController()
        abort = controller
        const k = previewKind(entry.name)
        const limit = PREVIEW_LIMITS[k]
        if (entry.size > limit) {
            view = { state: 'too-large', limit }
            return
        }
        if (k === 'image' && !/\.svg$/i.test(entry.name)) {
            view = { state: 'image', url: client.downloadUrl(path, true) }
            return
        }
        // streamed by the browser / pdf.js, with range requests
        if (k === 'video' || k === 'audio') {
            view = {
                state: 'media',
                kind: k,
                url: client.downloadUrl(path, true),
            }
            return
        }
        if (k === 'pdf') {
            view = { state: 'pdf', url: client.downloadUrl(path, true) }
            return
        }
        view = { state: 'loading' }
        try {
            const bytes = await client.fetchBytes(
                path,
                limit,
                controller.signal,
            )
            if (controller.signal.aborted) {
                return
            }
            if (k === 'image') {
                // The server sends SVG as sandboxed text/plain. Render it from a data:
                // URL, never a blob: one — a blob URL is same-origin, so opening the
                // image in a new tab would run the file's scripts on Warpgate's origin.
                // data: URLs have an opaque origin and can't be top-level navigated to.
                view = { state: 'image', url: svgDataUrl(bytes) }
                return
            }
            if (k === 'text') {
                view = looksBinary(bytes)
                    ? { state: 'binary' }
                    : { state: 'text', text: new TextDecoder().decode(bytes) }
                return
            }
            if (k === 'docx' || k === 'sheet') {
                view = { state: k, bytes }
                return
            }
            view = { state: 'sqlite', bytes, tables: null, summaryError: null }
            try {
                const tables = await summarizeSqlite(bytes)
                if (!controller.signal.aborted) {
                    view = {
                        state: 'sqlite',
                        bytes,
                        tables,
                        summaryError: null,
                    }
                }
            } catch (e) {
                if (!controller.signal.aborted) {
                    view = {
                        state: 'sqlite',
                        bytes,
                        tables: null,
                        summaryError: errorText(e),
                    }
                }
            }
        } catch (e) {
            if (controller.signal.aborted) {
                return
            }
            if (e instanceof Error && 'status' in e && e.status === 413) {
                view = { state: 'too-large', limit }
                return
            }
            view = { state: 'error', message: errorText(e) }
        }
    }

    $effect(() => {
        void path
        load()
    })

    onDestroy(() => {
        abort?.abort()
    })

    function showError(message: string): void {
        view = { state: 'error', message }
    }

    function mediaFailed(kind: 'video' | 'audio'): void {
        showError(
            `This ${kind} can't be played here: the browser doesn't support its format, or it couldn't be loaded. Download it to open it locally.`,
        )
    }

    async function openInViewer(bytes: Uint8Array): Promise<void> {
        opening = true
        try {
            await openSqliteViewer(entry.name, bytes, {
                aiSessionId: client.sessionId,
            })
        } catch (e) {
            showToast(`Couldn't open the SQLite viewer: ${errorText(e)}`)
        } finally {
            opening = false
        }
    }

    const meta = $derived(
        [
            formatSize(entry.size),
            entry.modified ? `modified ${formatModified(entry.modified)}` : '',
        ]
            .filter(Boolean)
            .join(' · '),
    )
</script>

<div class="preview">
    <div class="preview-head">
        <button
            type="button"
            class="icon-btn"
            aria-label="Back to folder"
            onclick={onClose}
        >
            <ArrowLeft size={16} />
        </button>
        <div class="title">
            <div class="name">{entry.name}</div>
            <div class="meta">{meta}</div>
        </div>
        <button type="button" class="accent-btn" onclick={onDownload}>
            <Download size={13} />Download
        </button>
    </div>

    {#if view.state === 'loading'}
        <div class="placeholder">Loading preview…</div>
    {:else if view.state === 'too-large'}
        <div class="placeholder">
            <CircleAlert size={22} />
            This file is too large to preview here (limit
            {formatSize(view.limit)}
            for
            {PREVIEW_KIND_LABELS[kind]}). Download it to open it locally.
        </div>
    {:else if view.state === 'error'}
        <div class="placeholder error">
            <CircleAlert size={22} />
            {view.message}
            <button type="button" class="plain-btn" onclick={load}>
                Retry
            </button>
        </div>
    {:else if view.state === 'binary'}
        <div class="placeholder">
            Preview isn't available for this file type. Download it to open it
            locally.
        </div>
    {:else if view.state === 'text'}
        <pre class="text">{view.text}</pre>
    {:else if view.state === 'image'}
        <div class="image">
            <img
                src={view.url}
                alt={entry.name}
                onerror={() =>
                    (view = {
                        state: 'error',
                        message: "Couldn't load this image",
                    })}
            >
        </div>
    {:else if view.state === 'media'}
        {@const media = view}
        <div class="media" class:audio={media.kind === 'audio'}>
            {#if media.kind === 'video'}
                <!-- svelte-ignore a11y_media_has_caption -->
                <!-- biome-ignore lint/a11y/useMediaCaption: remote files come without captions -->
                <video
                    src={media.url}
                    controls
                    playsinline
                    preload="metadata"
                    onerror={() => mediaFailed('video')}
                ></video>
            {:else}
                <div class="media-icon"><FileMusic size={40} /></div>
                <!-- biome-ignore lint/a11y/useMediaCaption: remote files come without captions -->
                <audio
                    src={media.url}
                    controls
                    preload="metadata"
                    onerror={() => mediaFailed('audio')}
                ></audio>
            {/if}
        </div>
    {:else if view.state === 'pdf'}
        <PdfViewer url={view.url} onError={showError} />
    {:else if view.state === 'docx'}
        <DocxViewer bytes={view.bytes} onError={showError} />
    {:else if view.state === 'sheet'}
        <SheetViewer bytes={view.bytes} onError={showError} />
    {:else if view.state === 'sqlite'}
        {@const db = view}
        <div class="db">
            <div class="db-head">
                <div class="db-icon"><Database size={20} /></div>
                <div>
                    <div class="db-title">SQLite database</div>
                    <div class="db-sub">
                        {#if db.tables}
                            {db.tables.length}
                            {db.tables.length === 1 ? 'table' : 'tables'}
                            · {formatSize(entry.size)}
                        {:else if db.summaryError}
                            {formatSize(entry.size)}
                        {:else}
                            Reading tables…
                        {/if}
                    </div>
                </div>
            </div>
            {#if db.tables?.length}
                <div class="db-tables">
                    {#each db.tables as table (table.name)}
                        <div class="db-table">
                            <Table size={14} />
                            <span class="tname">{table.name}</span>
                            <span class="rows"
                                >{table.rows.toLocaleString()}
                                rows</span
                            >
                        </div>
                    {/each}
                </div>
            {:else if db.summaryError}
                <div class="db-error">
                    <CircleAlert size={14} />Couldn't read the table list:
                    {db.summaryError}
                </div>
            {/if}
            <button
                type="button"
                class="accent-btn big"
                disabled={opening}
                onclick={() => openInViewer(db.bytes)}
            >
                <Table2 size={15} />
                {opening ? 'Opening…' : 'Open in SQLite viewer'}
            </button>
            <div class="db-hint">
                Or type <code>sqlite3 {entry.name}</code> in the terminal.
            </div>
        </div>
    {/if}
</div>

<style lang="scss">
    .preview {
        position: absolute;
        inset: 0;
        z-index: 6;
        display: flex;
        flex-direction: column;
        background: var(--wg-surface);
    }

    .preview-head {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 10px 12px;
        border-bottom: 1px solid var(--wg-line);

        .title {
            flex: 1;
            min-width: 0;
        }

        .name {
            font: 600 13px var(--wg-mono);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }

        .meta {
            font-size: 11px;
            color: var(--wg-muted);
        }
    }

    .icon-btn {
        display: grid;
        place-items: center;
        width: 32px;
        height: 32px;
        border-radius: 8px;
        border: 0;
        background: transparent;
        color: var(--wg-text);
        cursor: pointer;

        &:hover {
            background: var(--wg-surface2);
        }
    }

    .accent-btn {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        gap: 6px;
        height: 32px;
        padding: 0 10px;
        border-radius: 8px;
        border: 0;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        font: 600 12px var(--wg-sans);
        cursor: pointer;

        &.big {
            height: 42px;
            border-radius: 10px;
            font-size: 14px;
            gap: 8px;
        }

        &:disabled {
            opacity: 0.6;
            cursor: default;
        }
    }

    .plain-btn {
        background: none;
        border: 0;
        color: var(--wg-accent-strong);
        font: 500 13px var(--wg-sans);
        cursor: pointer;
    }

    .placeholder {
        flex: 1;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 10px;
        padding: 24px;
        text-align: center;
        color: var(--wg-muted);
        font-size: 13px;
        background: var(--wg-bg);

        &.error {
            color: var(--wg-danger);
        }
    }

    .text {
        flex: 1;
        margin: 0;
        overflow: auto;
        padding: 14px 16px;
        font: 400 12.5px/1.6 var(--wg-mono);
        white-space: pre-wrap;
        word-break: break-word;
        color: var(--wg-text);
        background: var(--wg-bg);
    }

    .image {
        flex: 1;
        min-height: 0;
        display: grid;
        place-items: center;
        padding: 20px;
        overflow: auto;
        background: repeating-conic-gradient(
                var(--wg-surface2) 0 25%,
                var(--wg-surface) 0 50%
            )
            0 0 / 16px 16px;

        img {
            max-width: 100%;
            max-height: 100%;
            object-fit: contain;
            border-radius: 6px;
        }
    }

    .media {
        flex: 1;
        min-height: 0;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 20px;
        padding: 12px;
        background: #000;

        &.audio {
            padding: 24px 16px;
            background: var(--wg-bg);
        }

        video {
            max-width: 100%;
            max-height: 100%;
            min-height: 0;
        }

        audio {
            width: min(480px, 100%);
        }
    }

    .media-icon {
        width: 88px;
        height: 88px;
        border-radius: 22px;
        display: grid;
        place-items: center;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
    }

    .db {
        flex: 1;
        overflow: auto;
        padding: 20px 16px;
        display: flex;
        flex-direction: column;
        gap: 16px;
        background: var(--wg-bg);
    }

    .db-head {
        display: flex;
        align-items: center;
        gap: 12px;
    }

    .db-icon {
        width: 44px;
        height: 44px;
        border-radius: 12px;
        flex: none;
        display: grid;
        place-items: center;
        background: var(--wg-accent-soft);
        color: var(--wg-accent-strong);
    }

    .db-title {
        font: 600 15px var(--wg-sans);
    }

    .db-sub {
        font-size: 13px;
        color: var(--wg-muted);
    }

    .db-tables {
        background: var(--wg-surface);
        border: 1px solid var(--wg-line);
        border-radius: 10px;
        overflow: hidden;
    }

    .db-table {
        display: flex;
        align-items: center;
        gap: 10px;
        padding: 9px 12px;
        border-bottom: 1px solid var(--wg-line);
        font: 400 13px var(--wg-mono);
        color: var(--wg-muted);

        &:last-child {
            border-bottom: 0;
        }

        .tname {
            flex: 1;
            min-width: 0;
            overflow: hidden;
            text-overflow: ellipsis;
            color: var(--wg-text);
        }

        .rows {
            font-size: 12px;
        }
    }

    .db-error {
        display: flex;
        align-items: center;
        gap: 8px;
        font-size: 13px;
        color: var(--wg-muted);
    }

    .db-hint {
        font-size: 12px;
        color: var(--wg-muted);
        text-align: center;

        code {
            font-family: var(--wg-mono);
            color: var(--wg-text);
        }
    }
</style>
