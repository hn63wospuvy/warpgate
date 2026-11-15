/**
 * Vietnamese input (Telex / VNI) for the on-screen keyboard.
 *
 * A terminal has no input method, so the keyboard composes the current word
 * itself: it keeps the keys typed since the word started, recomposes the word
 * on every key and sends backspaces + the changed tail to the shell.
 *
 * Words that aren't Vietnamese syllables (`ls`, `status`, `mysql`...) are left
 * exactly as typed, so shell commands still work with the mode switched on.
 */

export type VietMethod = 'telex' | 'vni'

// Tone index: 0 none, 1 sắc, 2 huyền, 3 hỏi, 4 ngã, 5 nặng
const TONED: Record<string, string> = {
    a: 'aáàảãạ',
    ă: 'ăắằẳẵặ',
    â: 'âấầẩẫậ',
    e: 'eéèẻẽẹ',
    ê: 'êếềểễệ',
    i: 'iíìỉĩị',
    o: 'oóòỏõọ',
    ô: 'ôốồổỗộ',
    ơ: 'ơớờởỡợ',
    u: 'uúùủũụ',
    ư: 'ưứừửữự',
    y: 'yýỳỷỹỵ',
}

interface VowelInfo {
    /** Vowel without tone (keeps â/ă/ê/ô/ơ/ư) */
    base: string
    tone: number
}

const VOWELS = new Map<string, VowelInfo>()
for (const [base, forms] of Object.entries(TONED)) {
    ;[...forms].forEach((c, tone) => {
        VOWELS.set(c, { base, tone })
    })
}

// Plain letter of a vowel/đ with all marks removed
const PLAIN: Record<string, string> = {
    ă: 'a',
    â: 'a',
    ê: 'e',
    ô: 'o',
    ơ: 'o',
    ư: 'u',
}

function lower(c: string): string {
    return c.toLowerCase()
}

function isUpper(c: string): boolean {
    return c !== c.toLowerCase()
}

function withCase(c: string, upper: boolean): string {
    return upper ? c.toUpperCase() : c
}

function vowelInfo(c: string): VowelInfo | undefined {
    return VOWELS.get(lower(c))
}

function isVowel(c: string): boolean {
    return VOWELS.has(lower(c))
}

function plain(c: string): string {
    const l = lower(c)
    const v = VOWELS.get(l)
    const base = v ? v.base : l
    return PLAIN[base] ?? base
}

function makeVowel(base: string, tone: number, upper: boolean): string {
    const forms = TONED[base]
    return withCase(forms ? ([...forms][tone] ?? base) : base, upper)
}

// --- Syllable structure ------------------------------------------------------

const INITIALS = [
    'ngh',
    'ch',
    'gh',
    'gi',
    'kh',
    'ng',
    'nh',
    'ph',
    'qu',
    'th',
    'tr',
    'b',
    'c',
    'd',
    'đ',
    'g',
    'h',
    'k',
    'l',
    'm',
    'n',
    'p',
    'q',
    'r',
    's',
    't',
    'v',
    'x',
]

// Vowel clusters with all marks removed (iê → ie, ươ → uo, ...)
const CLUSTERS = [
    'a',
    'e',
    'i',
    'o',
    'u',
    'y',
    'ai',
    'ao',
    'au',
    'ay',
    'eo',
    'eu',
    'ia',
    'ie',
    'iu',
    'oa',
    'oe',
    'oi',
    'oo',
    'ua',
    'ue',
    'ui',
    'uo',
    'uu',
    'uy',
    'ye',
    'ieu',
    'oai',
    'oao',
    'oay',
    'oeo',
    'uay',
    'uoi',
    'uou',
    'uya',
    'uye',
    'uyu',
    'yeu',
]
const CLUSTER_PREFIXES = new Set(
    CLUSTERS.flatMap(c => [...c].map((_, i) => c.slice(0, i + 1))),
)
const FINALS = new Set(['', 'c', 'ch', 'm', 'n', 'ng', 'nh', 'p', 't'])

interface Parts {
    initial: string
    vowel: string
    final: string
}

/**
 * Splits a (possibly unfinished) word into initial consonant, vowel cluster
 * and final consonant. Returns null when it can't be a Vietnamese syllable.
 */
function parse(word: string): Parts | null {
    const chars = [...word]
    const key = chars.map(plain).join('')
    for (const ini of [...INITIALS, '']) {
        if (!key.startsWith(ini)) {
            continue
        }
        const raw = chars.slice(0, ini.length).join('')
        let i = ini.length
        // "gi"/"qu" keep their vowel letter only when another vowel follows
        if (
            (ini === 'gi' || ini === 'qu') &&
            !(i < chars.length && isVowel(chars[i]!))
        ) {
            continue
        }
        const vStart = i
        while (i < chars.length && isVowel(chars[i]!)) {
            i++
        }
        const vowel = chars.slice(vStart, i).join('')
        const final = chars.slice(i).join('')
        const vKey = key.slice(vStart, i)
        const fKey = key.slice(i)
        if (!FINALS.has(fKey) || [...final].some(c => PLAIN[lower(c)])) {
            continue
        }
        if (vowel === '' ? final !== '' : !CLUSTER_PREFIXES.has(vKey)) {
            continue
        }
        if (vowel !== '' && fKey !== '' && !CLUSTERS.includes(vKey)) {
            continue
        }
        return { initial: raw, vowel, final }
    }
    return null
}

function isValid(word: string): boolean {
    return word === '' || parse(word) !== null
}

// --- Tones ---------------------------------------------------------------

function wordTone(word: string): number {
    for (const c of word) {
        const tone = vowelInfo(c)?.tone
        if (tone) {
            return tone
        }
    }
    return 0
}

function stripTone(word: string): string {
    return [...word]
        .map(c => {
            const v = vowelInfo(c)
            return v ? makeVowel(v.base, 0, isUpper(c)) : c
        })
        .join('')
}

/** Index (in code points) of the vowel that carries the tone, or -1 */
function tonePosition(word: string): number {
    const parts = parse(word)
    if (!parts?.vowel) {
        return -1
    }
    const start = [...parts.initial].length
    const vowel = [...parts.vowel]
    const marked = vowel.findIndex(c => {
        const base = vowelInfo(c)?.base ?? ''
        return base in PLAIN
    })
    if (marked >= 0) {
        // ươ: the tone goes on ơ
        const next = vowel[marked + 1]
        if (
            lower(vowel[marked]!).startsWith('ư') &&
            next &&
            vowelInfo(next)?.base === 'ơ'
        ) {
            return start + marked + 1
        }
        return start + marked
    }
    if (vowel.length === 1) {
        return start
    }
    if (vowel.length === 3 || parts.final) {
        return start + 1
    }
    return start
}

function placeTone(word: string, tone: number): string {
    const clean = stripTone(word)
    const pos = tonePosition(clean)
    if (pos < 0 || !tone) {
        return clean
    }
    const chars = [...clean]
    const c = chars[pos]!
    const v = vowelInfo(c)!
    chars[pos] = makeVowel(v.base, tone, isUpper(c))
    return chars.join('')
}

// --- Key handling ------------------------------------------------------------

const TELEX_TONES: Record<string, number> = { s: 1, f: 2, r: 3, x: 4, j: 5 }
const VNI_TONES: Record<string, number> = {
    '1': 1,
    '2': 2,
    '3': 3,
    '4': 4,
    '5': 5,
}

type Mark = 'hat' | 'horn' | 'breve' | 'w' | 'dstroke'

const MARKED: Record<Mark, Record<string, string>> = {
    hat: { a: 'â', e: 'ê', o: 'ô' },
    horn: { o: 'ơ', u: 'ư' },
    breve: { a: 'ă' },
    // Telex "w": ă, ơ or ư on whichever of a/o/u comes last
    w: { a: 'ă', o: 'ơ', u: 'ư' },
    dstroke: { d: 'đ' },
}

interface Step {
    word: string
    /** The key undid a mark/tone and was typed as a letter */
    undone?: boolean
}

/** Vowel positions of the word's vowel cluster */
function vowelIndices(word: string): number[] {
    const parts = parse(word)
    if (!parts) {
        return []
    }
    const start = [...parts.initial].length
    return [...parts.vowel].map((_, i) => start + i)
}

function applyTone(word: string, tone: number, key: string): Step | null {
    if (tonePosition(stripTone(word)) < 0) {
        return null
    }
    if (wordTone(word) === tone) {
        return { word: stripTone(word) + key, undone: true }
    }
    return { word: placeTone(word, tone) }
}

function applyMark(
    word: string,
    mark: Mark,
    key: string,
    letter?: string,
): Step | null {
    const chars = [...word]
    const table = MARKED[mark]
    if (mark === 'dstroke') {
        const first = chars[0]
        if (!first || !['d', 'đ'].includes(lower(first))) {
            return null
        }
        if (lower(first) === 'đ') {
            chars[0] = withCase('d', isUpper(first))
            return { word: chars.join('') + key, undone: true }
        }
        chars[0] = withCase('đ', isUpper(first))
        return { word: chars.join('') }
    }
    const indices = vowelIndices(word)
    const tone = wordTone(word)
    const setBase = (i: number, base: string) => {
        const c = chars[i]!
        chars[i] = makeVowel(base, 0, isUpper(c))
    }
    // u + o (+ w/7) → ươ, except after "q" where u is part of the initial
    if (mark === 'horn' || mark === 'w') {
        const uo = indices.find(
            (i, n) =>
                plain(chars[i]!) === 'u' &&
                indices[n + 1] === i + 1 &&
                plain(chars[i + 1]!) === 'o',
        )
        if (uo !== undefined) {
            const already =
                vowelInfo(chars[uo]!)?.base === 'ư' &&
                vowelInfo(chars[uo + 1]!)?.base === 'ơ'
            if (already) {
                setBase(uo, 'u')
                setBase(uo + 1, 'o')
                return {
                    word: placeTone(chars.join(''), tone) + key,
                    undone: true,
                }
            }
            setBase(uo, 'ư')
            setBase(uo + 1, 'ơ')
            return { word: placeTone(chars.join(''), tone) }
        }
    }
    for (const i of [...indices].reverse()) {
        const c = chars[i]!
        const p = plain(c)
        if (letter && p !== letter) {
            continue
        }
        const target = table[p]
        if (!target) {
            continue
        }
        if (vowelInfo(c)?.base === target) {
            setBase(i, p)
            return { word: placeTone(chars.join(''), tone) + key, undone: true }
        }
        setBase(i, target)
        return { word: placeTone(chars.join(''), tone) }
    }
    return null
}

function applyKey(word: string, key: string, method: VietMethod): Step | null {
    const k = lower(key)
    if (method === 'telex') {
        if (k in TELEX_TONES) {
            return applyTone(word, TELEX_TONES[k]!, key)
        }
        if (k === 'z') {
            return wordTone(word) ? { word: stripTone(word) } : null
        }
        if (k === 'a' || k === 'e' || k === 'o') {
            return applyMark(word, 'hat', key, k)
        }
        if (k === 'w') {
            return applyMark(word, 'w', key)
        }
        if (k === 'd') {
            return applyMark(word, 'dstroke', key)
        }
        return null
    }
    if (k in VNI_TONES) {
        return applyTone(word, VNI_TONES[k]!, key)
    }
    switch (k) {
        case '0':
            return wordTone(word) ? { word: stripTone(word) } : null
        case '6':
            return applyMark(word, 'hat', key)
        case '7':
            return applyMark(word, 'horn', key)
        case '8':
            return applyMark(word, 'breve', key)
        case '9':
            return applyMark(word, 'dstroke', key)
    }
    return null
}

/**
 * Composes the keys typed for one word. Falls back to the literal keys when
 * the result isn't a Vietnamese syllable.
 */
export function composeWord(keys: string, method: VietMethod): string {
    let word = ''
    // After an undo ("tooo" → "too") the rest of the word is typed as is
    let literal = false
    for (const key of keys) {
        const step: Step | null = literal ? null : applyKey(word, key, method)
        if (step) {
            word = step.word
            literal = !!step.undone
        } else {
            const tone = wordTone(word)
            word = tone && !literal ? placeTone(word + key, tone) : word + key
        }
    }
    return isValid(word) ? word : keys
}

/** Whether the key takes part in composing a word with this method */
export function isComposeKey(key: string, method: VietMethod): boolean {
    return method === 'vni' ? /^[a-z0-9]$/i.test(key) : /^[a-z]$/i.test(key)
}

/**
 * Tracks the word being typed and turns each key into the bytes to send:
 * backspaces over the part of the word that changed, then the new tail.
 */
export class VietComposer {
    private keys = ''
    private shown: string[] = []

    constructor(private readonly backspace: string) {}

    reset(): void {
        this.keys = ''
        this.shown = []
    }

    /** Returns the data to send for a letter (or VNI digit) key */
    type(key: string, method: VietMethod): string {
        this.keys += key
        const next = [...composeWord(this.keys, method)]
        let same = 0
        while (
            same < this.shown.length &&
            same < next.length &&
            this.shown[same] === next[same]
        ) {
            same++
        }
        const out =
            this.backspace.repeat(this.shown.length - same) +
            next.slice(same).join('')
        this.shown = next
        return out
    }

    /** Called for a backspace: drops the last character of the word */
    backspaced(): void {
        this.shown.pop()
        // Keep composing on top of what's left, as typed text
        this.keys = this.shown.join('')
    }
}
