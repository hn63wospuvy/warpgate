<script lang="ts">
    import { onDestroy } from 'svelte'

    interface Props {
        bytes: Uint8Array
        onError: (message: string) => void
    }

    let { bytes, onError }: Props = $props()

    // The document is rendered into a sandboxed frame without `allow-scripts`: nothing
    // in it can run script, whatever the file contains, and its styles can't leak into
    // the app. `allow-same-origin` only lets this component fill the frame in.
    const FRAME_DOC = `<!doctype html><html><head><meta charset="utf-8"><style>
html, body { margin: 0; background: transparent; }
body { overflow-x: hidden; }
.docx-wrapper { background: transparent !important; padding: 12px !important; }
.docx-wrapper > section.docx { box-shadow: 0 0 0 1px rgba(127,127,127,.25), 0 2px 8px rgba(0,0,0,.12) !important; margin-bottom: 12px !important; }
.wg-message { font: 13px system-ui, sans-serif; color: #888; text-align: center; padding: 32px 16px; }
</style></head><body><div class="wg-message">Rendering document…</div></body></html>`

    let frame = $state<HTMLIFrameElement>()
    let rendered = $state(false)
    let destroyed = false
    let resizeObserver: ResizeObserver | null = null

    onDestroy(() => {
        destroyed = true
        resizeObserver?.disconnect()
    })

    /** Scales the fixed-width pages down to fit narrow (phone) screens */
    function fitToWidth(doc: Document) {
        const wrapper = doc.querySelector<HTMLElement>('.docx-wrapper')
        if (!wrapper || !frame) {
            return
        }
        wrapper.style.zoom = ''
        const pages = wrapper.querySelectorAll<HTMLElement>('section.docx')
        let pageWidth = 0
        for (const page of pages) {
            pageWidth = Math.max(pageWidth, page.offsetWidth)
        }
        const available = frame.clientWidth - 24
        if (pageWidth > 0 && available > 0 && pageWidth > available) {
            wrapper.style.zoom = String(available / pageWidth)
        }
    }

    /** Links open in a new tab (never inside the frame, never `javascript:`) */
    function handleClick(event: MouseEvent) {
        const target = event.target as Element | null
        const link = target?.closest?.('a[href]')
        if (!link) {
            return
        }
        const href = link.getAttribute('href') ?? ''
        if (href.startsWith('#')) {
            return
        }
        event.preventDefault()
        if (/^(https?|mailto):/i.test(href)) {
            window.open(href, '_blank', 'noopener,noreferrer')
        }
    }

    async function onFrameLoad() {
        const el = frame
        const doc = el?.contentDocument
        if (!el || !doc || rendered) {
            return
        }
        try {
            const { renderAsync } = await import('docx-preview')
            if (destroyed) {
                return
            }
            const body = doc.body
            const container = doc.createElement('div')
            const styles = doc.createElement('div')
            await renderAsync(bytes, container, styles, {
                inWrapper: true,
                breakPages: true,
                ignoreLastRenderedPageBreak: true,
                // the page CSP blocks blob: images and fonts
                useBase64URL: true,
                // embedded HTML chunks would become nested frames
                renderAltChunks: false,
                experimental: false,
            })
            if (destroyed) {
                return
            }
            doc.head.append(...styles.childNodes)
            body.replaceChildren(...container.childNodes)
            doc.addEventListener('click', handleClick)
            rendered = true
            fitToWidth(doc)
            resizeObserver = new ResizeObserver(() => fitToWidth(doc))
            resizeObserver.observe(el)
        } catch (e) {
            if (!destroyed) {
                const message = e instanceof Error ? e.message : String(e)
                onError(
                    /zip|central directory|end of data/i.test(message)
                        ? "This file isn't a valid Word document"
                        : `Couldn't render this document: ${message}`,
                )
            }
        }
    }
</script>

<div class="docx">
    <iframe
        bind:this={frame}
        title="Document preview"
        sandbox="allow-same-origin"
        srcdoc={FRAME_DOC}
        onload={onFrameLoad}
    ></iframe>
</div>

<style lang="scss">
    .docx {
        flex: 1;
        min-height: 0;
        display: flex;
        background: var(--wg-bg);
    }

    iframe {
        flex: 1;
        width: 100%;
        height: 100%;
        border: 0;
        background: transparent;
        color-scheme: normal;
    }
</style>
