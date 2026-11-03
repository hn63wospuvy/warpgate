<script lang="ts">
    import { FastForward, Maximize, Pause, Play } from '@lucide/svelte'
    import { formatClock } from 'admin/status/sessionHelpers'
    import { PLAYBACK_SPEEDS } from './playbackController'

    // Shared controls for the recording players (terminal + desktop): play/pause,
    // elapsed time, optional LIVE button, a scrubber with an optional input-density
    // heatmap, playback speed and fullscreen. The parent owns the actual seek/playback
    // logic and passes it in, so protocol-specific behaviour (e.g. keyframe-aware
    // desktop seeks) stays out of here.
    interface Props {
        playing: boolean
        timestamp: number
        duration?: number
        seekInputValue: number
        hidden?: boolean
        // Show the LIVE button; `liveActive` highlights it when tailing the live edge.
        isLive?: boolean
        liveActive?: boolean
        // Optional per-bucket (0..1) input-density band drawn behind the scrubber.
        heatmap?: number[] | null
        speed?: number
        onSpeed?: (speed: number) => void
        onTogglePlaying: () => void
        onToggleFullscreen: () => void
        onGoLive: () => void
        // Called with the new scrubber position as a percentage (0..100).
        onSeek: (percent: number) => void
    }

    let {
        playing,
        timestamp,
        duration,
        seekInputValue = $bindable(),
        hidden = false,
        isLive = false,
        liveActive = false,
        heatmap = null,
        speed = 1,
        onSpeed,
        onTogglePlaying,
        onToggleFullscreen,
        onGoLive,
        onSeek,
    }: Props = $props()

    function isTextEntry(el: HTMLElement | null): boolean {
        if (!el) {
            return false
        }
        return (
            el.tagName === 'TEXTAREA' ||
            (el.tagName === 'INPUT' &&
                (el as HTMLInputElement).type !== 'range')
        )
    }

    function onKeydown(event: KeyboardEvent): void {
        if (event.key !== ' ' || isTextEntry(event.target as HTMLElement)) {
            return
        }
        event.preventDefault()
        onTogglePlaying()
    }
</script>

<svelte:window onkeydown={onKeydown} />

<div class="toolbar" class:invisible={hidden}>
    <button
        type="button"
        class="play"
        aria-label={playing ? 'Pause' : 'Play'}
        onclick={onTogglePlaying}
    >
        {#if playing}
            <Pause size={16} fill="currentColor" />
        {:else}
            <Play size={16} fill="currentColor" />
        {/if}
    </button>
    <span class="time">
        {formatClock(timestamp)}
        {#if duration !== undefined}
            <span class="total">&nbsp;/ {formatClock(duration)}</span>
        {/if}
    </span>
    {#if isLive}
        {#if liveActive}
            <span class="live-indicator">
                <span class="dot wg-pulse"></span>
                Live
            </span>
        {:else}
            <button
                type="button"
                class="go-live"
                title="Go live"
                onclick={onGoLive}
            >
                <FastForward size={14} />
                Go live
            </button>
        {/if}
    {/if}
    <div class="seek">
        {#if heatmap}
            <div class="heatmap" aria-hidden="true">
                {#each heatmap as v, i (i)}
                    <span style="opacity: {v}"></span>
                {/each}
            </div>
        {/if}
        <input
            type="range"
            min="0"
            max="100"
            step="0.001"
            aria-label="Seek"
            style="--progress: {seekInputValue}%"
            bind:value={seekInputValue}
            oninput={() => onSeek(seekInputValue)}
        >
    </div>
    {#if onSpeed}
        <fieldset class="speeds" aria-label="Playback speed">
            {#each PLAYBACK_SPEEDS as s (s)}
                <button
                    type="button"
                    class="speed"
                    class:active={speed === s}
                    aria-pressed={speed === s}
                    onclick={() => onSpeed(s)}
                >
                    {s}×
                </button>
            {/each}
        </fieldset>
    {/if}
    <button
        type="button"
        class="icon"
        aria-label="Fullscreen"
        title="Fullscreen"
        onclick={onToggleFullscreen}
    >
        <Maximize size={16} />
    </button>
</div>

<style lang="scss">
    .toolbar {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 10px 12px;
        padding: 12px 14px;
        background: var(--wg-term-bar);
        border-top: 1px solid rgba(255, 255, 255, 0.06);
        color: #e6e8e3;
    }

    button {
        appearance: none;
        cursor: pointer;
        font-family: var(--wg-sans);
    }

    .play {
        width: 38px;
        height: 38px;
        flex: none;
        border-radius: 99px;
        border: 0;
        background: var(--wg-term-accent);
        color: #06201b;
        display: grid;
        place-items: center;
        transition: transform 0.15s ease-out;

        &:hover {
            transform: scale(1.06);
        }
    }

    .time {
        font: 500 12px var(--wg-mono);
        min-width: 86px;
        white-space: nowrap;
        font-variant-numeric: tabular-nums;

        .total {
            color: #9aa09a;
        }
    }

    .live-indicator {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        color: var(--wg-term-accent);
        font: 600 11px var(--wg-mono);
        text-transform: uppercase;
        letter-spacing: 0.06em;

        .dot {
            width: 7px;
            height: 7px;
            border-radius: 99px;
            background: currentColor;
            animation: wgpulse 1.6s infinite;
        }
    }

    .go-live {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        height: 28px;
        padding: 0 10px;
        border-radius: 6px;
        border: 1px solid rgba(255, 255, 255, 0.14);
        background: transparent;
        color: #e6e8e3;
        font: 500 12px var(--wg-sans);

        &:hover {
            border-color: var(--wg-term-accent);
            color: var(--wg-term-accent);
        }
    }

    .seek {
        position: relative;
        flex: 1 1 160px;
        min-width: 120px;
        display: grid;
    }

    .heatmap {
        grid-area: 1 / 1;
        align-self: center;
        display: flex;
        height: 6px;
        border-radius: 3px;
        overflow: hidden;
        pointer-events: none;
        z-index: 0;
    }

    .heatmap span {
        flex: 1 1 0;
        background: var(--wg-term-accent);
    }

    input[type="range"] {
        grid-area: 1 / 1;
        align-self: center;
        appearance: none;
        -webkit-appearance: none;
        position: relative;
        z-index: 1;
        width: 100%;
        height: 6px;
        border-radius: 3px;
        background: linear-gradient(
                var(--wg-term-accent),
                var(--wg-term-accent)
            )
            0 0 / var(--progress, 0%) 100% no-repeat,
            rgba(255, 255, 255, 0.14);
        accent-color: var(--wg-term-accent);
        cursor: pointer;
        margin: 0;
    }

    .heatmap + input[type="range"] {
        background: linear-gradient(
                rgba(255, 255, 255, 0.35),
                rgba(255, 255, 255, 0.35)
            )
            0 0 / var(--progress, 0%) 100% no-repeat,
            rgba(255, 255, 255, 0.1);
    }

    input[type="range"]::-webkit-slider-thumb {
        -webkit-appearance: none;
        width: 14px;
        height: 14px;
        border-radius: 99px;
        background: #e6e8e3;
        border: 0;
        transition: transform 0.15s ease-out;
    }

    input[type="range"]:hover::-webkit-slider-thumb {
        transform: scale(1.2);
    }

    input[type="range"]::-moz-range-thumb {
        width: 14px;
        height: 14px;
        border-radius: 99px;
        background: #e6e8e3;
        border: 0;
    }

    input[type="range"]::-webkit-slider-runnable-track {
        -webkit-appearance: none;
        box-shadow: none;
        border: none;
        background: transparent;
    }

    .speeds {
        border: 0;
        margin: 0;
        min-width: 0;
        display: flex;
        gap: 4px;
    }

    .speed {
        height: 28px;
        padding: 0 8px;
        border-radius: 6px;
        border: 0;
        background: transparent;
        color: #9aa09a;
        font: 600 12px var(--wg-mono);

        &:hover {
            color: #e6e8e3;
        }

        &.active {
            background: rgba(127, 209, 185, 0.2);
            color: var(--wg-term-accent);
        }
    }

    .icon {
        width: 32px;
        height: 32px;
        display: grid;
        place-items: center;
        border-radius: 8px;
        border: 0;
        background: transparent;
        color: #9aa09a;

        &:hover {
            background: rgba(255, 255, 255, 0.08);
            color: #e6e8e3;
        }
    }
</style>
