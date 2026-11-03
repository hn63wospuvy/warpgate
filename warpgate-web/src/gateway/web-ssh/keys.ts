// Encodes on-screen keyboard presses into the byte sequences an xterm-compatible
// terminal sends, so remote programs (shells, vim, tmux, htop) see the same input
// as from a physical keyboard.

export interface Modifiers {
    ctrl: boolean
    alt: boolean
    shift: boolean
}

export type SpecialKey =
    | 'Escape'
    | 'Tab'
    | 'Enter'
    | 'Backspace'
    | 'Space'
    | 'Insert'
    | 'Delete'
    | 'Home'
    | 'End'
    | 'PageUp'
    | 'PageDown'
    | 'ArrowUp'
    | 'ArrowDown'
    | 'ArrowLeft'
    | 'ArrowRight'
    | 'F1'
    | 'F2'
    | 'F3'
    | 'F4'
    | 'F5'
    | 'F6'
    | 'F7'
    | 'F8'
    | 'F9'
    | 'F10'
    | 'F11'
    | 'F12'

export type KeyPress = { char: string } | { special: SpecialKey }

const ESC = '\x1b'

/** xterm modifier parameter: 1 + shift + 2·alt + 4·ctrl */
function modParam(mods: Modifiers): number {
    return 1 + (mods.shift ? 1 : 0) + (mods.alt ? 2 : 0) + (mods.ctrl ? 4 : 0)
}

// Ctrl+<char> for the non-letter keys xterm maps to C0 controls
const CTRL_SYMBOLS: Record<string, string> = {
    '@': '\x00',
    ' ': '\x00',
    '2': '\x00',
    '[': '\x1b',
    '3': '\x1b',
    '\\': '\x1c',
    '4': '\x1c',
    ']': '\x1d',
    '5': '\x1d',
    '^': '\x1e',
    '6': '\x1e',
    _: '\x1f',
    '-': '\x1f',
    '/': '\x1f',
    '7': '\x1f',
    '?': '\x7f',
    '8': '\x7f',
}

function encodeChar(char: string, mods: Modifiers): string {
    let out = char
    if (mods.shift && /^[a-z]$/.test(out)) {
        out = out.toUpperCase()
    }
    if (mods.ctrl) {
        if (/^[a-z]$/i.test(out)) {
            out = String.fromCharCode(out.toUpperCase().charCodeAt(0) & 0x1f)
        } else if (out in CTRL_SYMBOLS) {
            out = CTRL_SYMBOLS[out] as string
        }
    }
    return mods.alt ? ESC + out : out
}

// CSI final letters for keys that use the `CSI 1;m X` / `SS3 X` form
const LETTER_KEYS: Partial<Record<SpecialKey, string>> = {
    ArrowUp: 'A',
    ArrowDown: 'B',
    ArrowRight: 'C',
    ArrowLeft: 'D',
    Home: 'H',
    End: 'F',
}

const FUNCTION_LETTER_KEYS: Partial<Record<SpecialKey, string>> = {
    F1: 'P',
    F2: 'Q',
    F3: 'R',
    F4: 'S',
}

// Keys that use the `CSI n ~` / `CSI n;m ~` form
const TILDE_KEYS: Partial<Record<SpecialKey, number>> = {
    Insert: 2,
    Delete: 3,
    PageUp: 5,
    PageDown: 6,
    F5: 15,
    F6: 17,
    F7: 18,
    F8: 19,
    F9: 20,
    F10: 21,
    F11: 23,
    F12: 24,
}

function encodeSpecial(
    key: SpecialKey,
    mods: Modifiers,
    applicationCursor: boolean,
): string {
    const alt = mods.alt ? ESC : ''
    switch (key) {
        case 'Escape':
            return alt + ESC
        case 'Enter':
            return `${alt}\r`
        case 'Space':
            return mods.ctrl ? `${alt}\x00` : `${alt} `
        case 'Tab':
            return mods.shift ? `${ESC}[Z` : `${alt}\t`
        case 'Backspace':
            return mods.ctrl ? `${alt}\x08` : `${alt}\x7f`
        default:
            break
    }

    const m = modParam(mods)
    const letter = LETTER_KEYS[key]
    if (letter) {
        if (m > 1) {
            return `${ESC}[1;${m}${letter}`
        }
        return applicationCursor ? `${ESC}O${letter}` : `${ESC}[${letter}`
    }
    const fnLetter = FUNCTION_LETTER_KEYS[key]
    if (fnLetter) {
        return m > 1 ? `${ESC}[1;${m}${fnLetter}` : `${ESC}O${fnLetter}`
    }
    const code = TILDE_KEYS[key]
    if (code !== undefined) {
        return m > 1 ? `${ESC}[${code};${m}~` : `${ESC}[${code}~`
    }
    return ''
}

/**
 * Returns the bytes to send for a key press.
 * `applicationCursor` is the terminal's DECCKM state (vim, less and friends
 * switch arrows to the `ESC O A` form).
 */
export function encodeKey(
    key: KeyPress,
    mods: Modifiers,
    applicationCursor = false,
): string {
    if ('char' in key) {
        return encodeChar(key.char, mods)
    }
    return encodeSpecial(key.special, mods, applicationCursor)
}

/** Human-readable name of a combination, e.g. "Ctrl+Alt+→" */
export function describeCombo(mods: Modifiers, keyLabel = ''): string {
    const parts: string[] = []
    if (mods.ctrl) {
        parts.push('Ctrl')
    }
    if (mods.alt) {
        parts.push('Alt')
    }
    if (mods.shift) {
        parts.push('Shift')
    }
    if (keyLabel) {
        parts.push(keyLabel)
    }
    return parts.join('+')
}
