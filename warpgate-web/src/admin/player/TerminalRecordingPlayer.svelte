<script lang="ts">
    import { Play } from '@lucide/svelte'
    import { Spinner } from '@sveltestrap/sveltestrap'
    import { Terminal } from '@xterm/xterm'
    import type { Recording } from 'admin/lib/api'
    import { onDestroy, onMount } from 'svelte'
    import PlayerToolbar from './PlayerToolbar.svelte'
    import { PlaybackController } from './playbackController'
    import { type Keyframe, RangeStream } from './rangeStream'

    export let recording: Recording
    // Current playback position in seconds, for parents that follow along (e.g. a
    // command list). Output only.
    export let currentTime = 0

    // The first generation whose terminal recordings carry an `index.ndjson` sidecar.
    const INDEXED_GENERATION = 3
    // Replayed bytes are batched into xterm rather than written per recorded chunk.
    const WRITE_BATCH_CHARS = 8192

    const DATA_URL = `/@warpgate/admin/api/recordings/${recording.id}/data`
    const INDEX_URL = `/@warpgate/admin/api/recordings/${recording.id}/index`
    const STREAM_URL = `wss://${location.host}/@warpgate/admin/api/recordings/${recording.id}/stream`

    let containerElement: HTMLDivElement
    let rootElement: HTMLDivElement
    let seekInputValue = 0
    let resizeObserver: ResizeObserver | undefined
    let loading = true
    let ptyMode = false

    // Terminal sizes over time, from the index: a snapshot has to be restored at the size
    // it was taken at.
    let sizes: { time: number; cols: number; rows: number }[] = []
    // Set while the stream sits exactly on a keyframe, so the snapshot there is applied.
    // Snapshots met while playing forward are redundant — the screen already holds that
    // state — and applying one would reset the terminal, throwing away the scrollback.
    let atKeyframe = false
    let pendingWrite = ''

    const COLOR_NAMES = [
        'black',
        'red',
        'green',
        'yellow',
        'blue',
        'magenta',
        'cyan',
        'white',
        'brightBlack',
        'brightRed',
        'brightGreen',
        'brightYellow',
        'brightBlue',
        'brightMagenta',
        'brightCyan',
        'brightWhite',
    ]

    // The player chrome stays dark in both UI themes (the `--wg-term-*` tokens).
    function cssToken(name: string, fallback: string): string {
        const value = getComputedStyle(document.documentElement)
            .getPropertyValue(name)
            .trim()
        return value || fallback
    }

    const theme: Record<string, string> = {
        foreground: cssToken('--wg-term-fg', '#cfd3cc'),
        background: cssToken('--wg-term-bg', '#0c0e0f'),
        cursor: cssToken('--wg-term-accent', '#7fd1b9'),
        selectionBackground: 'rgba(127, 209, 185, 0.3)',
    }
    const colors = [
        '#1b1f22',
        '#e5786d',
        '#8fcf8a',
        '#e6c26e',
        '#7aa7e0',
        '#c49be0',
        '#7fd1b9',
        '#cfd3cc',
        '#5b6166',
        '#f0948a',
        '#a8e0a3',
        '#f0d690',
        '#9cc0f0',
        '#d8b6ef',
        '#a3e3d0',
        '#f4f5f2',
    ]
    for (let i = 0; i < COLOR_NAMES.length; i++) {
        // biome-ignore lint/style/noNonNullAssertion: x
        theme[COLOR_NAMES[i]!] = colors[i]!
    }

    // The raw stored items: `data`/`snapshot` are base64 of the exact terminal bytes
    // (lossless at rest). The lossy decode for display happens on the way to xterm.
    // A `snapshot` is a seek anchor: escape codes reproducing the whole screen.
    type TerminalItem =
        | { time: number; snapshot: string }
        | { time: number; stream?: 'Input' | 'Output' | 'Error'; data: string }
        | { time: number; cols: number; rows: number }

    // Lines of the append-only `index.ndjson`: seek anchors, the size to restore them at,
    // and a final duration marker.
    type IndexLine =
        | { type: 'keyframe'; time: number; offset: number }
        | { type: 'resize'; time: number; cols: number; rows: number }
        | { type: 'end'; time: number }

    function decodeBase64Lossy(b64: string): string {
        const bin = atob(b64)
        const bytes = new Uint8Array(bin.length)
        for (let i = 0; i < bin.length; i++) {
            bytes[i] = bin.charCodeAt(i)
        }
        // fatal:false replaces invalid sequences with U+FFFD — same as the
        // server's former from_utf8_lossy.
        return new TextDecoder('utf-8', { fatal: false }).decode(bytes)
    }

    const term = new Terminal()

    const player = new PlaybackController<TerminalItem>(
        { data: DATA_URL, stream: STREAM_URL },
        {
            // The anchor's snapshot repaints the screen at the size it was taken; reset
            // first so nothing from the position we're leaving survives.
            reset: async (kf: Keyframe) => {
                const size = sizeAt(kf.time)
                if (size) {
                    resize(size.cols, size.rows)
                }
                pendingWrite = ''
                await writeToTerminal('\x1bc')
                atKeyframe = true
            },
            apply: async item => {
                if ('cols' in item) {
                    await flush()
                    ptyMode ||= Boolean(item.cols)
                    resize(item.cols, item.rows)
                } else if ('snapshot' in item) {
                    if (atKeyframe) {
                        pendingWrite += decodeBase64Lossy(item.snapshot)
                    }
                } else if (item.stream !== 'Input') {
                    pendingWrite += decodeBase64Lossy(item.data)
                }
                atKeyframe = false
                if (pendingWrite.length > WRITE_BATCH_CHARS) {
                    await flush()
                }
            },
            // Snapshots are skipped: they only restate what the stream already put on screen.
            applyLive: async item => {
                if ('cols' in item) {
                    ptyMode ||= Boolean(item.cols)
                    resize(item.cols, item.rows)
                } else if ('data' in item && item.stream !== 'Input') {
                    await writeToTerminal(decodeBase64Lossy(item.data))
                }
            },
            flush,
        },
    )

    const { mode, timestamp, duration, seekPercent, sessionIsLive, speed } =
        player
    $: seekInputValue = $seekPercent
    $: currentTime = $timestamp

    /** Seek to `time` seconds, keeping the play/pause state */
    export function jumpTo(time: number) {
        player.jumpTo(time)
    }

    onDestroy(() => {
        player.destroy()
        resizeObserver?.disconnect()
    })

    onMount(async () => {
        if (recording.kind !== 'Terminal') {
            throw new Error('Invalid recording type')
        }

        term.open(containerElement)
        term.options.theme = theme
        term.options.fontFamily = cssToken(
            '--wg-mono',
            'ui-monospace, monospace',
        )
        term.options.scrollback = 100

        fitSize()
        resizeObserver = new ResizeObserver(fitSize)
        resizeObserver.observe(containerElement)

        if (recording.generation >= INDEXED_GENERATION) {
            await loadIndex()
        } else {
            await fakeIndex()
        }

        // Hold the spinner until the terminal reflects the recording.
        await player.paintInitial()
        player.start()
        loading = false
    })

    // Parse the whole (small) index once: seek anchors, the sizes to restore them at, and
    // the total duration.
    async function loadIndex() {
        const response = await fetch(INDEX_URL)
        if (!response.ok) {
            throw new Error(
                `Failed to fetch index: ${response.status} ${response.statusText}`,
            )
        }
        const keyframes: Keyframe[] = []
        let total = 0
        for (const line of (await response.text()).split('\n')) {
            if (!line.trim()) {
                continue
            }
            let entry: IndexLine
            try {
                entry = JSON.parse(line) as IndexLine
            } catch {
                continue
            }
            total = Math.max(total, entry.time)
            switch (entry.type) {
                case 'keyframe':
                    keyframes.push({ time: entry.time, offset: entry.offset })
                    break
                case 'resize':
                    sizes.push(entry)
                    ptyMode ||= Boolean(entry.cols)
                    break
                case 'end':
                    total = entry.time
                    break
            }
        }
        player.setIndex(keyframes, total)
    }

    // Recordings written before the index existed get one trivial anchor at the start of
    // the file, which is always valid — a fresh terminal replayed from byte 0 is correct.
    // Their duration isn't recorded anywhere, so stream the file once to find it (the
    // items are parsed for their timestamps and dropped, never retained).
    async function fakeIndex() {
        const scan = new RangeStream(DATA_URL)
        await scan.openAt(0, new AbortController().signal)
        let total = 0
        for (;;) {
            const item = await scan.next<TerminalItem>()
            if (!item) {
                break
            }
            total = Math.max(total, item.time)
            if ('cols' in item) {
                ptyMode ||= Boolean(item.cols)
            }
        }
        scan.abort()
        player.setIndex([{ time: 0, offset: 0 }], total)
    }

    async function writeToTerminal(data: string) {
        if (!ptyMode) {
            data = data.replace(/\n/g, '\r\n')
        }
        await new Promise<void>(r => term.write(data, r))
    }

    async function flush() {
        const pending = pendingWrite
        pendingWrite = ''
        if (pending) {
            await writeToTerminal(pending)
        }
    }

    // The terminal size in effect at `time`, or null when the recording has no size
    // information before it (an exec channel, or a pre-index recording).
    function sizeAt(time: number): { cols: number; rows: number } | null {
        let best: { cols: number; rows: number } | null = null
        for (const size of sizes) {
            if (size.time > time) {
                break
            }
            best = size
        }
        return best
    }

    let metricsCanvas: HTMLCanvasElement
    function fitSize() {
        metricsCanvas ??= document.createElement('canvas')
        const context = metricsCanvas.getContext('2d')
        if (!context) {
            throw new Error('Failed to get canvas context')
        }
        const probeFontSize = 100
        context.font = `${probeFontSize}px ${term.options.fontFamily ?? 'monospace'}`
        const metrics = context.measureText('W')

        const fontWidthRatio = metrics.width / probeFontSize
        const fontHeightRatio =
            (metrics.fontBoundingBoxAscent + metrics.fontBoundingBoxDescent) /
            probeFontSize
        const fontMaxWidth = containerElement.clientWidth / term.cols
        const fontMaxHeight = containerElement.clientHeight / term.rows
        term.options.fontSize = Math.floor(
            Math.min(
                fontMaxWidth / fontWidthRatio,
                fontMaxHeight /
                    fontHeightRatio /
                    (term.options.lineHeight ?? 1),
            ),
        )
    }

    function resize(cols: number, rows: number) {
        if (term.cols === cols && term.rows === rows) {
            return
        }
        if (cols && rows) {
            term.resize(cols, rows)
        }
        fitSize()
    }

    function toggleFullscreen() {
        if (document.fullscreenElement) {
            document.exitFullscreen()
        } else {
            rootElement.requestFullscreen()
        }
    }
</script>

<div class="root" bind:this={rootElement}>
    {#if loading}
        <Spinner color="light" />
    {/if}

    {#if !loading && $mode === 'paused'}
        <button
            type="button"
            class="pause-overlay"
            aria-label="Play"
            on:click={() => player.togglePlaying()}
        >
            <Play size={22} fill="currentColor" />
        </button>
    {/if}

    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div
        class="container"
        class:invisible={loading}
        on:click={() => player.togglePlaying()}
        role="img"
        bind:this={containerElement}
    ></div>

    <PlayerToolbar
        playing={$mode !== 'paused'}
        timestamp={$timestamp}
        duration={$duration}
        speed={$speed}
        onSpeed={s => player.setSpeed(s)}
        bind:seekInputValue
        hidden={loading}
        isLive={$sessionIsLive === true}
        liveActive={$mode === 'live'}
        onTogglePlaying={() => player.togglePlaying()}
        onToggleFullscreen={toggleFullscreen}
        onGoLive={() => player.goLive()}
        onSeek={pct => player.scrub(($duration * pct) / 100)}
    />
</div>

<style lang="scss">
    @import "../../../node_modules/@xterm/xterm/css/xterm.css";

    .root {
        border-radius: var(--wg-radius-lg);
        border: 1px solid rgba(255, 255, 255, 0.06);
        background: var(--wg-term-bg);
        overflow: hidden;
        position: relative;
        contain: content;
        display: flex;
        flex-direction: column;
        flex: 1 0 0;
        min-height: 380px;
    }

    .container {
        padding: 16px 18px;
        margin: auto;
        min-height: 0;
        flex-grow: 1;

        display: flex;
        align-items: center;
    }

    :global(.xterm) {
        cursor: pointer !important;
        margin:auto;
    }

    :global(.xterm-viewport) {
        background: none !important;
    }

    .root > :global(.spinner-border), .pause-overlay {
        position: absolute;
        left: 50%;
        top: calc(50% - 31px);
        z-index: 1;
    }

    .root > :global(.spinner-border) {
        margin: -12px 0 0 -12px;
        color: var(--wg-term-accent);
    }

    .pause-overlay {
        appearance: none;
        width: 56px;
        height: 56px;
        margin: -28px 0 0 -28px;
        border: 0;
        border-radius: 99px;
        display: grid;
        place-items: center;
        background: rgba(127, 209, 185, 0.9);
        color: #06201b;
        box-shadow: 0 8px 24px -8px rgba(0, 0, 0, 0.6);
        cursor: pointer;
    }
</style>
