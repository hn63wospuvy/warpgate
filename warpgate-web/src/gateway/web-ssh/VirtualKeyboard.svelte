<script lang="ts">
    import {
        ArrowBigUp,
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        ChevronDown,
        ClipboardPaste,
        CornerDownLeft,
        Delete,
        Languages,
    } from '@lucide/svelte'
    import { onDestroy } from 'svelte'
    import {
        describeCombo,
        encodeKey,
        type KeyPress,
        type Modifiers,
        type SpecialKey,
    } from './keys'
    import { isComposeKey, VietComposer, type VietMethod } from './vietnamese'

    interface Props {
        /** Sends already-encoded bytes to the active shell */
        onSend: (data: string) => void
        /** Pastes text into the active shell (bracketed paste aware) */
        onPaste: (text: string) => void
        onHide: () => void
        /** DECCKM state of the active terminal */
        applicationCursor: () => boolean
        disabled?: boolean
        /** Changes when input goes to another shell (resets the word being typed) */
        target?: unknown
    }

    const {
        onSend,
        onPaste,
        onHide,
        applicationCursor,
        disabled = false,
        target,
    }: Props = $props()

    type Mod = keyof Modifiers
    type Layer = 'abc' | 'sym' | 'sym2' | 'fn'
    type Icon = typeof ArrowUp

    interface Key {
        label: string
        /** Accessible name when the label is a symbol or icon */
        name?: string
        icon?: Icon
        press?: KeyPress
        mod?: Mod
        layer?: Layer
        /** Relative width (flex-grow) */
        w?: number
        repeat?: boolean
        tone?: 'muted' | 'accent'
    }

    const char = (c: string, name?: string): Key => ({
        label: c,
        name,
        press: { char: c },
        repeat: true,
    })
    const special = (
        special: SpecialKey,
        label: string,
        extra: Partial<Key> = {},
    ): Key => ({ label, press: { special }, name: special, ...extra })
    const chars = (s: string) => [...s].map(c => char(c))

    const arrows: Key[] = [
        special('ArrowLeft', '←', { icon: ArrowLeft, repeat: true }),
        special('ArrowUp', '↑', { icon: ArrowUp, repeat: true }),
        special('ArrowDown', '↓', { icon: ArrowDown, repeat: true }),
        special('ArrowRight', '→', { icon: ArrowRight, repeat: true }),
    ]

    const topRow: Key[] = [
        special('Escape', 'Esc', { tone: 'muted' }),
        special('Tab', 'Tab', { tone: 'muted' }),
        { label: 'Ctrl', mod: 'ctrl', tone: 'muted' },
        { label: 'Alt', mod: 'alt', tone: 'muted' },
        { label: 'Fn', layer: 'fn', tone: 'muted' },
        ...arrows,
    ]

    const backspace = special('Backspace', '⌫', {
        icon: Delete,
        w: 1.5,
        repeat: true,
        tone: 'muted',
    })
    const shift: Key = {
        label: 'Shift',
        name: 'Shift',
        icon: ArrowBigUp,
        mod: 'shift',
        w: 1.5,
        tone: 'muted',
    }

    function bottomRow(layerKey: Key): Key[] {
        return [
            { ...layerKey, w: 1.5, tone: 'muted' },
            char('~'),
            char('/'),
            special('Space', 'space', { w: 4, repeat: true }),
            char('-'),
            char('|'),
            special('Enter', '⏎', {
                icon: CornerDownLeft,
                w: 1.5,
                tone: 'accent',
            }),
        ]
    }

    const LAYERS: Record<Layer, Key[][]> = {
        abc: [
            chars('qwertyuiop'),
            chars('asdfghjkl'),
            [shift, ...chars('zxcvbnm'), backspace],
            bottomRow({ label: '123', layer: 'sym' }),
        ],
        sym: [
            chars('1234567890'),
            [...chars('-/:;()$&@'), char('"', 'double quote')],
            [
                { label: '#+=', layer: 'sym2', w: 1.5, tone: 'muted' },
                ...chars(".,?!'`="),
                backspace,
            ],
            bottomRow({ label: 'ABC', layer: 'abc' }),
        ],
        sym2: [
            chars('[]{}#%^*+='),
            [...chars('_|~<>'), char('\\', 'backslash'), ...chars('`\'";')],
            [
                { label: '123', layer: 'sym', w: 1.5, tone: 'muted' },
                ...chars('.,?!:&@'),
                backspace,
            ],
            bottomRow({ label: 'ABC', layer: 'abc' }),
        ],
        fn: [
            Array.from({ length: 10 }, (_, i) =>
                special(`F${i + 1}` as SpecialKey, `F${i + 1}`),
            ),
            [
                special('F11', 'F11'),
                special('F12', 'F12'),
                special('Home', 'Home'),
                special('End', 'End'),
                special('PageUp', 'PgUp', { repeat: true }),
                special('PageDown', 'PgDn', { repeat: true }),
                special('Insert', 'Ins'),
                special('Delete', 'Del', { repeat: true }),
            ],
            [shift, ...chars('<>[]{}'), backspace],
            bottomRow({ label: 'ABC', layer: 'abc' }),
        ],
    }

    let layer: Layer = $state('abc')
    const rows = $derived(LAYERS[layer])

    // Modifier state: tap once = applies to the next key, tap twice = locked.
    // Holding a modifier while pressing other keys applies it only while held.
    type ModState = 'off' | 'once' | 'locked'
    let modState: Record<Mod, ModState> = $state({
        ctrl: 'off',
        alt: 'off',
        shift: 'off',
    })
    let held: Record<Mod, boolean> = $state({
        ctrl: false,
        alt: false,
        shift: false,
    })
    // Whether a key was pressed while the modifier was held down
    const usedWhileHeld: Record<Mod, boolean> = {
        ctrl: false,
        alt: false,
        shift: false,
    }

    const MODS: Mod[] = ['ctrl', 'alt', 'shift']
    const active = $derived({
        ctrl: held.ctrl || modState.ctrl !== 'off',
        alt: held.alt || modState.alt !== 'off',
        shift: held.shift || modState.shift !== 'off',
    })
    const comboHint = $derived(describeCombo(active))
    const upper = $derived(active.shift && layer === 'abc')

    function keyLabel(key: Key): string {
        return upper && key.press && 'char' in key.press
            ? key.label.toUpperCase()
            : key.label
    }

    // --- Vietnamese input (Telex / VNI) --------------------------------------
    type VietMode = 'off' | VietMethod
    const VIET_MODES: VietMode[] = ['off', 'telex', 'vni']
    const VIET_LABELS: Record<VietMode, string> = {
        off: 'EN',
        telex: 'VI · Telex',
        vni: 'VI · VNI',
    }
    function loadVietMode(): VietMode {
        try {
            const saved = localStorage.warpgateWebSSHVietnamese
            return VIET_MODES.includes(saved) ? saved : 'off'
        } catch {
            return 'off'
        }
    }
    let vietMode: VietMode = $state(loadVietMode())
    const composer = new VietComposer(
        encodeKey(
            { special: 'Backspace' },
            { ctrl: false, alt: false, shift: false },
        ),
    )

    function cycleVietMode() {
        vietMode =
            VIET_MODES[(VIET_MODES.indexOf(vietMode) + 1) % VIET_MODES.length]!
        composer.reset()
        try {
            localStorage.warpgateWebSSHVietnamese = vietMode
        } catch {
            // Storage unavailable; the choice lasts for this page only
        }
    }

    $effect(() => {
        // A different shell, or a reconnect: the word on screen isn't ours
        void target
        void disabled
        composer.reset()
    })

    function encode(press: KeyPress): string {
        if (
            vietMode !== 'off' &&
            'char' in press &&
            !active.ctrl &&
            !active.alt &&
            isComposeKey(press.char, vietMode)
        ) {
            const c = active.shift ? press.char.toUpperCase() : press.char
            return composer.type(c, vietMode)
        }
        if (
            'special' in press &&
            press.special === 'Backspace' &&
            !active.ctrl &&
            !active.alt
        ) {
            composer.backspaced()
        } else {
            composer.reset()
        }
        return encodeKey(press, active, applicationCursor())
    }

    function fire(key: Key) {
        if (!key.press || disabled) {
            return
        }
        const data = encode(key.press)
        if (!data) {
            return
        }
        onSend(data)
        navigator.vibrate?.(5)
        for (const mod of MODS) {
            if (held[mod]) {
                usedWhileHeld[mod] = true
            }
            if (modState[mod] === 'once') {
                modState[mod] = 'off'
            }
        }
    }

    // --- Auto-repeat for held keys ------------------------------------------
    let repeatDelay: ReturnType<typeof setTimeout> | undefined
    let repeatTimer: ReturnType<typeof setInterval> | undefined

    function stopRepeat() {
        clearTimeout(repeatDelay)
        clearInterval(repeatTimer)
        repeatDelay = undefined
        repeatTimer = undefined
    }

    onDestroy(stopRepeat)

    function onKeyDown(e: PointerEvent, key: Key) {
        // Keep focus (and the blinking cursor) in the terminal
        e.preventDefault()
        if (disabled) {
            return
        }
        try {
            // Deliver pointerup here even if the finger slides off the key
            ;(e.currentTarget as HTMLElement).setPointerCapture(e.pointerId)
        } catch {
            // Not an active pointer (e.g. synthetic events); the key still works
        }
        if (key.mod) {
            held[key.mod] = true
            usedWhileHeld[key.mod] = false
            return
        }
        if (key.layer) {
            layer = layer === key.layer ? 'abc' : key.layer
            return
        }
        fire(key)
        if (key.repeat) {
            stopRepeat()
            repeatDelay = setTimeout(() => {
                repeatTimer = setInterval(() => fire(key), 60)
            }, 400)
        }
    }

    function onKeyUp(key: Key) {
        stopRepeat()
        if (!key.mod || !held[key.mod]) {
            return
        }
        held[key.mod] = false
        if (usedWhileHeld[key.mod]) {
            // Used as a chord (held while tapping another key): leave it as it was
            return
        }
        const next: Record<ModState, ModState> = {
            off: 'once',
            once: 'locked',
            locked: 'off',
        }
        modState[key.mod] = next[modState[key.mod]]
    }

    async function paste() {
        try {
            const text = await navigator.clipboard.readText()
            if (text) {
                composer.reset()
                onPaste(text)
            }
        } catch {
            // Clipboard read denied or unavailable; nothing to paste
        }
    }

    function isPressed(key: Key): boolean {
        if (key.mod) {
            return active[key.mod]
        }
        return !!key.layer && key.layer === layer && key.layer !== 'abc'
    }
</script>

<!-- biome-ignore lint/a11y/useSemanticElements: a keyboard is a group of controls, not a form fieldset -->
<div class="vkbd" class:disabled role="group" aria-label="On-screen keyboard">
    <div class="vkbd-bar">
        <span class="combo" aria-live="polite">
            {#if comboHint}
                {comboHint}
                + …
            {:else}
                Ctrl/Alt/Shift: tap = next key · 2× = lock
            {/if}
        </span>
        <button
            type="button"
            class="bar-btn"
            class:on={vietMode !== 'off'}
            tabindex="-1"
            title="Vietnamese typing: English → Telex → VNI"
            aria-label="Vietnamese typing: {VIET_LABELS[vietMode]}"
            onpointerdown={e => e.preventDefault()}
            onclick={cycleVietMode}
        >
            <Languages size={14} />{VIET_LABELS[vietMode]}
        </button>
        <button
            type="button"
            class="bar-btn"
            tabindex="-1"
            onpointerdown={e => e.preventDefault()}
            onclick={paste}
        >
            <ClipboardPaste size={14} />Paste
        </button>
        <button
            type="button"
            class="bar-btn"
            tabindex="-1"
            aria-label="Hide keyboard"
            onpointerdown={e => e.preventDefault()}
            onclick={onHide}
        >
            <ChevronDown size={16} />
        </button>
    </div>

    {#each [topRow, ...rows] as row, i (`${layer}-${i}`)}
        <div class="vkbd-row" class:top={i === 0}>
            {#each row as key, j (`${key.label}-${j}`)}
                {@const Icon = key.icon}
                <button
                    type="button"
                    tabindex="-1"
                    class="key {key.tone ?? ''}"
                    class:mod={!!key.mod}
                    class:pressed={isPressed(key)}
                    class:locked={!!key.mod && modState[key.mod] === 'locked'}
                    style:flex-grow={key.w ?? 1}
                    aria-label={key.name ?? keyLabel(key)}
                    aria-pressed={key.mod || key.layer
                        ? isPressed(key)
                        : undefined}
                    onpointerdown={e => onKeyDown(e, key)}
                    onpointerup={() => onKeyUp(key)}
                    onpointercancel={() => onKeyUp(key)}
                    oncontextmenu={e => e.preventDefault()}
                >
                    {#if Icon}
                        <Icon size={17} />
                    {:else}
                        {keyLabel(key)}
                    {/if}
                </button>
            {/each}
        </div>
    {/each}
</div>

<style lang="scss">
    .vkbd {
        flex: none;
        display: flex;
        flex-direction: column;
        gap: 5px;
        padding: 6px 4px calc(6px + env(safe-area-inset-bottom, 0px));
        background: var(--wg-term-bar);
        border-top: 1px solid rgba(255, 255, 255, 0.08);
        user-select: none;
        -webkit-user-select: none;
        -webkit-touch-callout: none;

        &.disabled {
            opacity: 0.5;
        }
    }

    .vkbd-bar {
        display: flex;
        align-items: center;
        gap: 6px;
        padding: 0 4px;
        min-height: 28px;
    }

    .combo {
        flex: 1;
        min-width: 0;
        font: 500 12px var(--wg-mono);
        color: #9a9fa6;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
    }

    .bar-btn {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        height: 28px;
        padding: 0 10px;
        border: 0;
        border-radius: 7px;
        background: rgba(255, 255, 255, 0.06);
        color: #cfd3cc;
        font: 500 12px var(--wg-sans);
        cursor: pointer;
        touch-action: manipulation;

        &.on {
            background: var(--wg-term-accent);
            color: #06201b;
        }
    }

    .vkbd-row {
        display: flex;
        gap: 5px;

        &.top {
            padding-bottom: 3px;
            margin-bottom: 1px;
            border-bottom: 1px solid rgba(255, 255, 255, 0.06);
        }
    }

    .key {
        flex: 1 1 0;
        min-width: 0;
        height: 42px;
        display: grid;
        place-items: center;
        padding: 0;
        border: 0;
        border-radius: 7px;
        background: #2a2e33;
        color: #e9eaeb;
        font: 500 16px var(--wg-mono);
        box-shadow: 0 1px 0 rgba(0, 0, 0, 0.4);
        cursor: pointer;
        touch-action: manipulation;

        &:active {
            background: #3a4047;
        }

        &.muted {
            background: #1f2327;
            color: #b5bac0;
            font: 600 12px var(--wg-sans);
        }

        &.accent {
            background: var(--wg-term-accent);
            color: #06201b;
        }

        &.pressed {
            background: var(--wg-term-accent);
            color: #06201b;
        }

        &.locked {
            box-shadow: inset 0 -3px 0 #06201b;
        }
    }

    .vkbd-row.top .key {
        height: 38px;
    }

    @media (min-width: 700px) {
        .vkbd {
            align-items: center;
        }

        .vkbd-bar,
        .vkbd-row {
            width: 100%;
            max-width: 760px;
        }
    }
</style>
