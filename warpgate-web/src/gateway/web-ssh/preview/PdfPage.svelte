<script lang="ts">
    import type {
        PDFDocumentProxy,
        PDFPageProxy,
        RenderTask,
    } from 'pdfjs-dist/legacy/build/pdf.mjs'
    import { onDestroy } from 'svelte'

    interface Props {
        doc: PDFDocumentProxy
        pageNumber: number
        /** CSS width to render at */
        width: number
        /** Height / width to reserve before the page itself is loaded */
        defaultAspect: number
        /** Scroll container, for lazy rendering */
        root: HTMLElement
    }

    let { doc, pageNumber, width, defaultAspect, root }: Props = $props()

    // iOS Safari refuses canvases above ~16.7M pixels
    const MAX_CANVAS_PIXELS = 16_000_000

    let host = $state<HTMLDivElement>()
    let aspect = $state<number | null>(null)
    let visible = $state(false)
    let failed = $state(false)
    let page: PDFPageProxy | null = null
    let task: RenderTask | null = null
    /** Width the current canvas was rendered at */
    let renderedWidth = 0

    const height = $derived(Math.round(width * (aspect ?? defaultAspect)))

    $effect(() => {
        const el = host
        if (!el) {
            return
        }
        // render a screenful ahead; free canvases far out of view
        const observer = new IntersectionObserver(
            entries => {
                for (const entry of entries) {
                    visible = entry.isIntersecting
                }
            },
            { root, rootMargin: '150% 50%' },
        )
        observer.observe(el)
        return () => observer.disconnect()
    })

    $effect(() => {
        const w = width
        if (visible) {
            if (w !== renderedWidth) {
                void render(w)
            }
        } else {
            release()
        }
    })

    onDestroy(release)

    function release() {
        task?.cancel()
        task = null
        if (renderedWidth) {
            host?.replaceChildren()
            renderedWidth = 0
            page?.cleanup()
        }
    }

    async function render(cssWidth: number) {
        task?.cancel()
        task = null
        try {
            page ??= await doc.getPage(pageNumber)
            const base = page.getViewport({ scale: 1 })
            aspect = base.height / base.width
            const cssHeight = cssWidth * aspect
            const dpr = window.devicePixelRatio || 1
            const outputScale = Math.min(
                dpr,
                Math.sqrt(MAX_CANVAS_PIXELS / (cssWidth * cssHeight)),
            )
            const viewport = page.getViewport({
                scale: (cssWidth / base.width) * outputScale,
            })
            // drawn off-screen and swapped in, so re-rendering on zoom doesn't flash
            const canvas = document.createElement('canvas')
            canvas.width = Math.floor(viewport.width)
            canvas.height = Math.floor(viewport.height)
            const current = page.render({ canvas, viewport })
            task = current
            await current.promise
            if (task !== current || !visible) {
                return
            }
            task = null
            host?.replaceChildren(canvas)
            renderedWidth = cssWidth
            failed = false
        } catch (e) {
            if (
                e instanceof Error &&
                e.name === 'RenderingCancelledException'
            ) {
                return
            }
            console.warn(`PDF page ${pageNumber}:`, e)
            failed = true
        }
    }
</script>

<div
    class="page"
    style:width="{width}px"
    style:height="{height}px"
    data-page={pageNumber}
>
    <div class="canvas" bind:this={host}></div>
    {#if failed}
        <div class="failed">Couldn't render page {pageNumber}</div>
    {/if}
</div>

<style lang="scss">
    .page {
        position: relative;
        flex: none;
        background: #fff;
        border-radius: 2px;
        box-shadow:
            0 0 0 1px var(--wg-line),
            0 2px 8px rgba(0, 0, 0, 0.12);
        overflow: hidden;
    }

    .canvas,
    .canvas :global(canvas) {
        display: block;
        width: 100%;
        height: 100%;
    }

    .failed {
        position: absolute;
        inset: 0;
        display: grid;
        place-items: center;
        color: #666;
        font: 400 12px var(--wg-sans);
    }
</style>
