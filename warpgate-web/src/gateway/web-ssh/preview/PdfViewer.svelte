<script lang="ts">
    import {
        ExternalLink,
        Lock,
        MoveHorizontal,
        ZoomIn,
        ZoomOut,
    } from '@lucide/svelte'
    import type {
        PDFDocumentLoadingTask,
        PDFDocumentProxy,
    } from 'pdfjs-dist/legacy/build/pdf.mjs'
    // The legacy build: the modern one calls JS APIs that shipping phone browsers
    // (iOS Safari in particular) don't have yet. The worker is a Vite-emitted asset,
    // so it loads from our own origin as the CSP requires.
    import workerSrc from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url'
    import { onDestroy, onMount } from 'svelte'
    import PdfPage from './PdfPage.svelte'

    interface Props {
        /** Inline download URL; pdf.js streams it and uses range requests */
        url: string
        onError: (message: string) => void
    }

    let { url, onError }: Props = $props()

    // Copied there at build time (see vite.config.ts)
    const PDFJS_ASSETS = `${import.meta.env.BASE_URL.replace(/\/?$/, '/')}assets/pdfjs/`

    const ZOOM_STEPS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4]
    const MIN_ZOOM = 0.5
    const MAX_ZOOM = 4
    const PAGE_GAP = 12
    const PADDING = 12

    let doc = $state.raw<PDFDocumentProxy | null>(null)
    let task: PDFDocumentLoadingTask | null = null
    let aspect = $state(11 / 8.5)
    let zoom = $state(1)
    let scroller = $state<HTMLDivElement>()
    let viewWidth = $state(0)
    let currentPage = $state(1)
    let progress = $state<number | null>(null)
    let passwordPrompt = $state<{
        retry: boolean
        submit: (password: string) => void
    } | null>(null)
    let password = $state('')
    let destroyed = false

    /** Page width at zoom 1: the viewer's width, capped so a page isn't huge on desktop */
    const fitWidth = $derived(
        Math.max(120, Math.min(viewWidth - PADDING * 2, 1000)),
    )
    const pageWidth = $derived(Math.round(fitWidth * zoom))

    function errorText(e: unknown): string {
        if (e && typeof e === 'object' && 'status' in e && e.status) {
            return `Couldn't load this PDF (HTTP ${e.status})`
        }
        if (e instanceof Error && e.name === 'InvalidPDFException') {
            return "This file isn't a valid PDF"
        }
        return e instanceof Error ? e.message : String(e)
    }

    onMount(async () => {
        try {
            const pdfjs = await import('pdfjs-dist/legacy/build/pdf.mjs')
            if (destroyed) {
                return
            }
            pdfjs.GlobalWorkerOptions.workerSrc = workerSrc
            task = pdfjs.getDocument({
                url,
                // decoders for JPEG 2000 / JBIG2 images (common in scans)
                wasmUrl: `${PDFJS_ASSETS}wasm/`,
                standardFontDataUrl: `${PDFJS_ASSETS}standard_fonts/`,
                cMapUrl: `${PDFJS_ASSETS}cmaps/`,
                iccUrl: `${PDFJS_ASSETS}iccs/`,
                enableXfa: false,
                // fetch what's needed to show the visible pages, not the whole file
                disableAutoFetch: true,
            })
            task.onProgress = ({
                loaded,
                total,
            }: {
                loaded: number
                total: number
            }) => {
                progress = total ? Math.min(1, loaded / total) : null
            }
            task.onPassword = (
                submit: (password: string) => void,
                reason: number,
            ) => {
                password = ''
                passwordPrompt = {
                    // 2 = PasswordResponses.INCORRECT_PASSWORD
                    retry: reason === 2,
                    submit,
                }
            }
            const loaded = await task.promise
            if (destroyed) {
                return
            }
            const first = await loaded.getPage(1)
            const vp = first.getViewport({ scale: 1 })
            aspect = vp.height / vp.width
            doc = loaded
            passwordPrompt = null
        } catch (e) {
            if (!destroyed) {
                onError(errorText(e))
            }
        }
    })

    onDestroy(() => {
        destroyed = true
        void task?.destroy()
    })

    function submitPassword(event: SubmitEvent) {
        event.preventDefault()
        const prompt = passwordPrompt
        if (prompt) {
            passwordPrompt = null
            prompt.submit(password)
        }
    }

    function setZoom(next: number) {
        const el = scroller
        if (!el || next === zoom) {
            return
        }
        // keep the same spot of the document in view
        const ratio = next / zoom
        const top = el.scrollTop + el.clientHeight / 2
        const left = el.scrollLeft + el.clientWidth / 2
        zoom = next
        requestAnimationFrame(() => {
            el.scrollTop = top * ratio - el.clientHeight / 2
            el.scrollLeft = left * ratio - el.clientWidth / 2
        })
    }

    function zoomBy(direction: 1 | -1) {
        const next =
            direction > 0
                ? ZOOM_STEPS.find(z => z > zoom + 1e-6)
                : ZOOM_STEPS.findLast(z => z < zoom - 1e-6)
        if (next !== undefined) {
            setZoom(next)
        }
    }

    let scrollFrame = 0
    function onScroll() {
        if (scrollFrame) {
            return
        }
        scrollFrame = requestAnimationFrame(() => {
            scrollFrame = 0
            const el = scroller
            if (!el || !doc) {
                return
            }
            // pages all start out at the first page's size; close enough to count by
            const pageHeight = pageWidth * aspect + PAGE_GAP
            const mid = el.scrollTop + el.clientHeight / 3 - PADDING
            currentPage = Math.min(
                doc.numPages,
                Math.max(1, Math.floor(mid / pageHeight) + 1),
            )
        })
    }
</script>

<div class="pdf">
    <div class="toolbar">
        <button
            type="button"
            class="tool"
            aria-label="Zoom out"
            disabled={!doc || zoom <= MIN_ZOOM}
            onclick={() => zoomBy(-1)}
        >
            <ZoomOut size={16} />
        </button>
        <button
            type="button"
            class="tool zoom-label"
            aria-label="Fit to width"
            title="Fit to width"
            disabled={!doc}
            onclick={() => setZoom(1)}
        >
            {#if zoom === 1}
                <MoveHorizontal size={14} />
            {:else}
                {Math.round(zoom * 100)}%
            {/if}
        </button>
        <button
            type="button"
            class="tool"
            aria-label="Zoom in"
            disabled={!doc || zoom >= MAX_ZOOM}
            onclick={() => zoomBy(1)}
        >
            <ZoomIn size={16} />
        </button>
        <div class="pages-label">
            {#if doc}
                {currentPage}
                / {doc.numPages}
            {/if}
        </div>
        <a
            class="tool"
            href={url}
            target="_blank"
            rel="noopener noreferrer"
            title="Open in the browser's PDF viewer"
            aria-label="Open in a new tab"
        >
            <ExternalLink size={15} />
        </a>
    </div>

    <div
        class="scroller"
        bind:this={scroller}
        bind:clientWidth={viewWidth}
        onscroll={onScroll}
    >
        {#if passwordPrompt}
            <form class="password" onsubmit={submitPassword}>
                <Lock size={22} />
                <div>
                    {passwordPrompt.retry
                        ? 'Wrong password, try again'
                        : 'This PDF is password protected'}
                </div>
                <!-- svelte-ignore a11y_autofocus -->
                <input
                    type="password"
                    autocomplete="off"
                    placeholder="Password"
                    aria-label="PDF password"
                    bind:value={password}
                    autofocus
                >
                <button type="submit" class="open-btn">Open</button>
            </form>
        {:else if !doc}
            <div class="loading">
                Loading PDF…
                {#if progress !== null && progress < 1}
                    {' '}{Math.round(progress * 100)}%
                {/if}
            </div>
        {:else if scroller && viewWidth > 0}
            <div
                class="pages"
                style:padding="{PADDING}px"
                style:gap="{PAGE_GAP}px"
            >
                {#each { length: doc.numPages } as _, i (i)}
                    <PdfPage
                        {doc}
                        pageNumber={i + 1}
                        width={pageWidth}
                        defaultAspect={aspect}
                        root={scroller}
                    />
                {/each}
            </div>
        {/if}
    </div>
</div>

<style lang="scss">
    .pdf {
        flex: 1;
        min-height: 0;
        display: flex;
        flex-direction: column;
        background: var(--wg-bg);
    }

    .toolbar {
        display: flex;
        align-items: center;
        gap: 2px;
        padding: 4px 8px;
        border-bottom: 1px solid var(--wg-line);
        background: var(--wg-surface);
    }

    .tool {
        display: inline-grid;
        place-items: center;
        min-width: 32px;
        height: 32px;
        padding: 0 6px;
        border: 0;
        border-radius: 8px;
        background: transparent;
        color: var(--wg-text);
        font: 500 12px var(--wg-sans);
        cursor: pointer;
        text-decoration: none;

        &:hover:not(:disabled) {
            background: var(--wg-surface2);
        }

        &:disabled {
            opacity: 0.4;
            cursor: default;
        }
    }

    .zoom-label {
        min-width: 48px;
        font-variant-numeric: tabular-nums;
    }

    .pages-label {
        flex: 1;
        text-align: center;
        font: 500 12px var(--wg-sans);
        color: var(--wg-muted);
        font-variant-numeric: tabular-nums;
    }

    .scroller {
        flex: 1;
        min-height: 0;
        overflow: auto;
        overscroll-behavior: contain;
        -webkit-overflow-scrolling: touch;
    }

    .pages {
        // wider than the viewer when zoomed in: scrollable to both edges
        width: max-content;
        min-width: 100%;
        box-sizing: border-box;
        display: flex;
        flex-direction: column;
        align-items: center;
    }

    .loading,
    .password {
        height: 100%;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 10px;
        padding: 24px;
        color: var(--wg-muted);
        font-size: 13px;
        text-align: center;
    }

    .password input {
        width: min(260px, 100%);
        height: 36px;
        padding: 0 10px;
        border-radius: 8px;
        border: 1px solid var(--wg-line-strong);
        background: var(--wg-surface);
        color: var(--wg-text);
        font: 400 14px var(--wg-sans);
    }

    .open-btn {
        height: 34px;
        padding: 0 16px;
        border: 0;
        border-radius: 8px;
        background: var(--wg-accent);
        color: var(--wg-accent-ink);
        font: 600 13px var(--wg-sans);
        cursor: pointer;
    }
</style>
