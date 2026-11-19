<script lang="ts" module>
    export const THEME = {
        // Matches --wg-term-bg / --wg-term-fg / --wg-term-accent
        foreground: '#cfd3cc',
        background: '#0c0e0f',
        cursor: '#7fd1b9',
        colors: [
            '#000000',
            '#ff615a',
            '#b1e969',
            '#ebd99c',
            '#5da9f6',
            '#e86aff',
            '#82fff7',
            '#dedacf',
            '#313131',
            '#f58c80',
            '#ddf88f',
            '#eee5b2',
            '#a5c7ff',
            '#ddaaff',
            '#b7fff9',
            '#ffffff',
        ],
    }
</script>
<script lang="ts">
    import {
        Button,
        Modal,
        ModalBody,
        ModalFooter,
    } from '@sveltestrap/sveltestrap'
    import { FitAddon } from '@xterm/addon-fit'
    import { Unicode11Addon } from '@xterm/addon-unicode11'
    import { Terminal } from '@xterm/xterm'
    import { onDestroy } from 'svelte'
    import * as Zmodem from 'zmodem.js'
    import type { TerminalAccess, TerminalRow } from './web-ssh/ai/runner'
    import { parseOsc7, parseOsc52 } from './web-ssh/format'
    import { attachTouchScroll } from './web-ssh/touchScroll'

    enum ZmodemFeedResult {
        Consumed = 'consumed',
        Passthrough = 'passthrough',
    }

    interface ZmodemDetection {
        deny: () => void
        confirm: () => unknown
    }

    class ZmodemSession {
        // biome-ignore lint/suspicious/noExplicitAny: no types
        private sentry: any
        // biome-ignore lint/suspicious/noExplicitAny: no types
        private session: any = null
        private active = false

        confirmPending = $state(false)
        private confirmResolve: ((accepted: boolean) => void) | null = null

        constructor(
            private writeToTerminal: (data: Uint8Array) => void,
            private sendToHost: (data: Uint8Array) => void,
        ) {
            this.sentry = new Zmodem.Sentry({
                to_terminal: (octets: number[]) => {
                    if (this.active && this.session) {
                        this.writeToTerminal(Uint8Array.from(octets))
                    }
                },
                sender: (octets: number[]) => {
                    this.sendToHost(Uint8Array.from(octets))
                },
                on_detect: (detection: ZmodemDetection) => {
                    this.handleDetect(detection)
                },
                on_retract: () => {
                    this.session = null
                    this.active = false
                },
            })
        }

        feed(data: Uint8Array): ZmodemFeedResult {
            if (this.active || this.session) {
                try {
                    this.sentry.consume(data)
                } catch {
                    try {
                        this.session?.abort()
                    } catch {
                        // ignore
                    }
                    this.session = null
                    this.active = false
                }
                return ZmodemFeedResult.Consumed
            }

            try {
                this.sentry.consume(data)
            } catch {
                // Ignore detection errors when no session is active.
            }
            return ZmodemFeedResult.Passthrough
        }

        resolveConfirm(accepted: boolean): void {
            this.confirmPending = false
            this.confirmResolve?.(accepted)
            this.confirmResolve = null
        }

        destroy(): void {
            this.sentry.destroy?.()
        }

        private askConfirm(): Promise<boolean> {
            return new Promise(resolve => {
                this.confirmResolve = resolve
                this.confirmPending = true
            })
        }

        private async handleDetect(detection: ZmodemDetection): Promise<void> {
            const accepted = await this.askConfirm()
            if (!accepted) {
                detection.deny()
                return
            }

            this.active = true
            this.session = detection.confirm()

            try {
                if (this.session.type === 'send') {
                    await this.sendFile()
                } else {
                    // biome-ignore lint/suspicious/noExplicitAny: no types
                    this.session.on('offer', (xfer: any) => {
                        this.receiveFile(xfer).catch(() => {
                            try {
                                xfer.skip()
                            } catch {
                                // ignore
                            }
                        })
                    })
                    this.session.start()
                    await new Promise(resolve =>
                        this.session.on('session_end', resolve),
                    )
                }
            } catch {
                try {
                    this.session.abort()
                } catch {
                    //ignore
                }
            } finally {
                this.session = null
                this.active = false
            }
        }

        // biome-ignore lint/suspicious/noExplicitAny: no types
        private async receiveFile(xfer: any): Promise<void> {
            const chunks: Uint8Array[] = []
            await xfer.accept({
                on_input: (chunk: ArrayLike<number>) => {
                    chunks.push(Uint8Array.from(chunk))
                },
            })

            const { name } = xfer.get_details() as { name: string }
            const blob = new Blob(chunks as unknown as BlobPart[], {
                type: 'application/octet-stream',
            })

            const url = URL.createObjectURL(blob)
            const link = document.createElement('a')
            link.href = url
            link.download = name
            document.body.appendChild(link)
            link.click()

            setTimeout(() => {
                document.body.removeChild(link)
                URL.revokeObjectURL(url)
            }, 100)
        }

        private async sendFile(): Promise<void> {
            const file = await new Promise<File | null>(resolve => {
                const input = document.createElement('input')
                input.type = 'file'
                input.multiple = false
                input.onchange = () => resolve(input.files?.[0] ?? null)
                input.click()
            })

            if (!file) {
                await this.session.close()
                return
            }

            const xfer = await this.session.send_offer({
                name: file.name,
                size: file.size,
                mode: 0o0666,
                mtime: Math.floor(file.lastModified / 1000),
            })

            if (xfer) {
                await xfer.send(new Uint8Array(await file.arrayBuffer()))
                await xfer.end()
            }

            await this.session.close()
        }
    }

    interface Props {
        active: boolean
        fontSize: number
        readOnly: boolean
        onInput: (data: Uint8Array) => void
        onResize: (cols: number, rows: number) => void
        onTitleChange: (title: string) => void
        /** Shell working directory, as reported via OSC 7 */
        onCwdChange?: (path: string) => void
        /** false when the on-screen keyboard replaces the device's own keyboard */
        nativeKeyboard?: boolean
        /** An image was pasted (the page uploads it and pastes its path) */
        onPasteImage?: (image: File) => void
    }

    let {
        active,
        fontSize,
        readOnly,
        onInput,
        onResize,
        onTitleChange,
        onCwdChange,
        nativeKeyboard = true,
        onPasteImage,
    }: Props = $props()

    const TERMINAL_FONT =
        '"JetBrains Mono", monospace-fallback, ui-monospace, monospace'

    const terminal = new Terminal({
        allowProposedApi: true,
        cursorBlink: true,
        theme: {
            foreground: THEME.foreground,
            background: THEME.background,
            cursor: THEME.cursor,
            black: THEME.colors[0],
            red: THEME.colors[1],
            green: THEME.colors[2],
            yellow: THEME.colors[3],
            blue: THEME.colors[4],
            magenta: THEME.colors[5],
            cyan: THEME.colors[6],
            white: THEME.colors[7],
            brightBlack: THEME.colors[8],
            brightRed: THEME.colors[9],
            brightGreen: THEME.colors[10],
            brightYellow: THEME.colors[11],
            brightBlue: THEME.colors[12],
            brightMagenta: THEME.colors[13],
            brightCyan: THEME.colors[14],
            brightWhite: THEME.colors[15],
        },
        fontFamily: TERMINAL_FONT,
        lineHeight: 1.15,
        // Programs that take the mouse (Claude Code, vim, htop) disable drag-to-select;
        // Shift+drag still selects natively, and on macOS so does Option+drag
        macOptionClickForcesSelection: true,
    })

    const fitAddon = new FitAddon()
    terminal.loadAddon(fitAddon)

    const inputEncoder = new TextEncoder()
    const zmodem = new ZmodemSession(
        data => terminal.write(data),
        data => onInput(data),
    )

    terminal.onData(data => {
        onInput(inputEncoder.encode(data))
    })
    terminal.onTitleChange(t => onTitleChange(t))
    // OSC 7 (`ESC ] 7 ; file://host/path BEL`) lets the files panel follow the shell
    terminal.parser.registerOscHandler(7, data => {
        const path = parseOsc7(data)
        if (path) {
            onCwdChange?.(path)
        }
        return true
    })

    // OSC 52: a program copying to the clipboard, e.g. Claude Code after a mouse selection
    // (tmux passes it on). Honoured only right after the user clicked or typed in this
    // terminal, so neither the remote host nor someone else in a shared shell can fill
    // this viewer's clipboard on their own.
    const OSC52_ACTIVITY_WINDOW_MS = 5000
    let lastUserActivity = 0
    function noteUserActivity() {
        lastUserActivity = Date.now()
    }
    terminal.parser.registerOscHandler(52, data => {
        const text = parseOsc52(data)
        if (
            text !== null &&
            Date.now() - lastUserActivity < OSC52_ACTIVITY_WINDOW_MS &&
            navigator.clipboard?.writeText
        ) {
            navigator.clipboard.writeText(text).catch(err => {
                console.warn('Could not copy to the clipboard', err)
            })
        }
        return true
    })
    terminal.loadAddon(new Unicode11Addon())
    terminal.unicode.activeVersion = '11'

    $effect(() => {
        terminal.options.fontSize = fontSize
        fitAddon.fit()
        onResize(terminal.cols, terminal.rows)
    })

    $effect(() => {
        terminal.options.disableStdin = readOnly
    })

    // inputmode="none" keeps focus (and the cursor) in the terminal without
    // popping up the phone's keyboard, so the on-screen one can take its place
    function applyInputMode() {
        if (nativeKeyboard) {
            terminal.textarea?.removeAttribute('inputmode')
        } else {
            terminal.textarea?.setAttribute('inputmode', 'none')
        }
    }

    $effect(applyInputMode)

    $effect(() => {
        if (!active) {
            return
        }
        requestAnimationFrame(() => {
            terminal.focus()
        })
    })

    /** When output last reached the terminal (used to detect an idle shell) */
    let lastOutputAt = 0

    export function write(data: Uint8Array): void {
        lastOutputAt = Date.now()
        if (zmodem.feed(data) === ZmodemFeedResult.Passthrough) {
            terminal.write(data, () => {
                lastOutputAt = Date.now()
            })
        }
    }

    export function fit(): void {
        fitAddon.fit()
        onResize(terminal.cols, terminal.rows)
    }

    export function focus(): void {
        terminal.focus()
    }

    /** Sends input as if typed (used by the on-screen keyboard) */
    export function sendInput(data: string): void {
        if (!readOnly) {
            terminal.input(data, true)
        }
    }

    export function paste(text: string): void {
        if (!readOnly) {
            terminal.paste(text)
        }
    }

    export function applicationCursor(): boolean {
        return terminal.modes.applicationCursorKeysMode
    }

    export function getSize(): { cols: number; rows: number } {
        return { cols: terminal.cols, rows: terminal.rows }
    }

    /** Lets the AI assistant type commands and read their output */
    export function terminalAccess(): TerminalAccess {
        return {
            submit(command: string) {
                if (readOnly || disposed) {
                    return
                }
                // bracketed paste (when the shell supports it) keeps tabs and
                // newlines literal; Enter then runs the whole thing
                terminal.paste(command)
                terminal.input('\r', true)
            },
            type(data: string) {
                if (!readOnly && !disposed) {
                    terminal.input(data, true)
                }
            },
            isWritable: () => !readOnly && !disposed,
            isAlternateScreen: () =>
                terminal.buffer.active.type === 'alternate',
            cursor() {
                const buffer = terminal.buffer.active
                const row = buffer.baseY + buffer.cursorY
                const line = buffer.getLine(row)
                return {
                    row,
                    before:
                        line?.translateToString(false, 0, buffer.cursorX) ?? '',
                    after: line?.translateToString(true, buffer.cursorX) ?? '',
                }
            },
            markCursorLine: () => terminal.registerMarker(0) ?? null,
            readRows(from: number, to: number) {
                const buffer = terminal.buffer.active
                const rows: TerminalRow[] = []
                for (
                    let i = Math.max(0, from);
                    i < Math.min(to, buffer.length);
                    i++
                ) {
                    const line = buffer.getLine(i)
                    rows.push({
                        text: line?.translateToString(true) ?? '',
                        wrapped: !!line?.isWrapped,
                    })
                }
                return rows
            },
            tailLines(count: number) {
                const buffer = terminal.buffer.active
                const end = buffer.baseY + buffer.cursorY + 1
                const lines: string[] = []
                for (let i = Math.max(0, end - count); i < end; i++) {
                    lines.push(buffer.getLine(i)?.translateToString(true) ?? '')
                }
                return lines
            },
            lastOutputAt: () => lastOutputAt,
        }
    }

    // --- Pasting images ------------------------------------------------------
    // Programs on the target (e.g. Claude Code) can't read this browser's
    // clipboard, so a pasted image is uploaded and its path pasted instead.

    /** An image in a paste, unless it also carries text (some apps attach a picture of copied text) */
    function pastedImage(data: DataTransfer | null): File | null {
        if (!data || data.getData('text/plain')) {
            return null
        }
        for (const item of Array.from(data.items)) {
            if (item.kind === 'file' && item.type.startsWith('image/')) {
                return item.getAsFile()
            }
        }
        return null
    }

    /** Runs before xterm's own paste handler on its textarea */
    function onPasteCapture(e: ClipboardEvent) {
        if (!onPasteImage || readOnly) {
            return
        }
        const image = pastedImage(e.clipboardData)
        if (image) {
            e.preventDefault()
            e.stopImmediatePropagation()
            onPasteImage(image)
        }
    }

    /**
     * Ctrl+V is ^V to the terminal (vim's block select, `quoted-insert`), and
     * is how Claude Code pastes images. Where the browser lets the page read
     * the clipboard (Chromium), Ctrl+V with an image in it pastes the image;
     * otherwise it still sends ^V.
     */
    let clipboardReadable = false
    async function checkClipboardReadable() {
        try {
            const status = await navigator.permissions.query({
                name: 'clipboard-read' as PermissionName,
            })
            clipboardReadable =
                status.state !== 'denied' && !!navigator.clipboard?.read
            status.onchange = () => {
                clipboardReadable = status.state !== 'denied'
            }
        } catch {
            // Firefox / Safari: no such permission, reading needs a gesture menu
            clipboardReadable = false
        }
    }

    async function clipboardImage(): Promise<File | null> {
        try {
            const items = await navigator.clipboard.read()
            for (const item of items) {
                if (item.types.includes('text/plain')) {
                    return null
                }
                const type = item.types.find(t => t.startsWith('image/'))
                if (type) {
                    const blob = await item.getType(type)
                    return new File([blob], 'clipboard', { type })
                }
            }
        } catch {
            // permission refused or nothing readable
        }
        return null
    }

    terminal.attachCustomKeyEventHandler(e => {
        if (
            e.type === 'keydown' &&
            e.key.toLowerCase() === 'v' &&
            e.ctrlKey &&
            !e.shiftKey &&
            !e.altKey &&
            !e.metaKey &&
            onPasteImage &&
            clipboardReadable &&
            !readOnly
        ) {
            e.preventDefault()
            clipboardImage().then(image => {
                if (image) {
                    onPasteImage(image)
                } else {
                    terminal.input('\x16', true)
                }
            })
            return false
        }
        return true
    })

    function mountTerminal(el: HTMLDivElement) {
        el.addEventListener('paste', onPasteCapture, true)
        el.addEventListener('pointerdown', noteUserActivity, true)
        el.addEventListener('pointerup', noteUserActivity, true)
        el.addEventListener('keydown', noteUserActivity, true)
        void checkClipboardReadable()
        // Open only once the web font is available so xterm measures the right glyph size
        const fontReady = Promise.race([
            document.fonts?.load(`${fontSize}px "JetBrains Mono"`),
            new Promise(resolve => setTimeout(resolve, 1500)),
        ]).catch(() => null)
        fontReady.then(() => {
            if (disposed) {
                return
            }
            terminal.open(el)
            applyInputMode()
            detachTouchScroll = attachTouchScroll(el, terminal, sendInput)
            requestAnimationFrame(() => {
                fitAddon.fit()
                onResize(terminal.cols, terminal.rows)
                if (active) {
                    terminal.focus()
                }
            })
        })
        return { destroy() {} }
    }

    let disposed = false
    let detachTouchScroll: (() => void) | undefined

    onDestroy(() => {
        disposed = true
        detachTouchScroll?.()
        zmodem.destroy()
        terminal.dispose()
    })
</script>

<div
    class="position-absolute top-0 start-0 w-100 h-100"
    class:d-none={!active}
    use:mountTerminal
></div>

<Modal isOpen={zmodem.confirmPending} backdrop="static" keyboard={false}>
    <ModalBody>
        The remote side wants to start a ZMODEM file transfer. Accept?
    </ModalBody>
    <ModalFooter>
        <Button
            color="secondary"
            class="modal-button"
            onclick={() => zmodem.resolveConfirm(false)}
        >
            Reject
        </Button>
        <Button
            color="primary"
            class="modal-button"
            onclick={() => zmodem.resolveConfirm(true)}
        >
            Accept
        </Button>
    </ModalFooter>
</Modal>

<style lang="scss">
    @import "../../node_modules/@xterm/xterm/css/xterm.css";

    :global(.xterm) {
        height: 100%;
        padding: 12px 6px 6px 16px;
    }

    :global(.xterm-viewport) {
        overflow-y: hidden !important;
        background: transparent !important;
    }
</style>
