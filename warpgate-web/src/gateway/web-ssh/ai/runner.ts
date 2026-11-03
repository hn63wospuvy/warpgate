// Runs AI-proposed commands in a shell tab and captures their output from the
// terminal buffer. No runtime imports, so it can be tested with plain Node
// against a fake terminal.
//
// How it works:
// - before typing, wait until the shell looks idle: no output for
//   `idleQuietMs` and the text before the cursor ends like a prompt;
// - put an xterm marker on the prompt line, type the command and Enter;
// - done when output has been quiet for `doneQuietMs`, the cursor is on a
//   later line than the marker, and that line looks like a prompt again
//   (same prompt text as before, or a generic `$ # % >` ending);
// - the output is the text between the command line and the new prompt;
// - if output stops while the cursor sits after text that isn't a prompt
//   (`[sudo] password for x:`, `Continue? [y/N]`), the command is waiting for
//   input: the caller is told so it can ask the user, and the inactivity
//   timeout is paused for up to `inputWaitMs`.

export interface TerminalRow {
    text: string
    /** true when this row continues the previous one (soft wrap) */
    wrapped: boolean
}

export interface CursorState {
    /** Absolute buffer row of the cursor */
    row: number
    /** Text of the cursor row up to the cursor */
    before: string
    /** Text of the cursor row after the cursor */
    after: string
}

export interface LineMarker {
    readonly line: number
    readonly isDisposed: boolean
    dispose(): void
}

/** What the runner needs from a terminal tab (implemented by WebSshTab) */
export interface TerminalAccess {
    /** Types the command (bracketed paste when supported) and presses Enter */
    submit(command: string): void
    isWritable(): boolean
    isAlternateScreen(): boolean
    cursor(): CursorState
    /** Marker on the cursor's current row */
    markCursorLine(): LineMarker | null
    /** Rows [from, to) of the active buffer */
    readRows(from: number, to: number): TerminalRow[]
    /** Last `count` rows of the buffer, as plain text */
    tailLines(count: number): string[]
    /** Timestamp (ms) of the last output written to the terminal */
    lastOutputAt(): number
    /** Sends raw input to the shell, exactly as if typed */
    type(data: string): void
}

export interface RunnerTimings {
    /** Quiet period before the shell counts as idle */
    idleQuietMs: number
    /** How long to wait for the shell to become idle before giving up */
    idleWaitMs: number
    /** Quiet period after which a command counts as finished */
    doneQuietMs: number
    /** Quiet period after which a non-prompt line counts as asking for input */
    inputQuietMs: number
    /** No output and no input for this long: give up */
    timeoutMs: number
    /** How long to wait for the user to answer an input prompt */
    inputWaitMs: number
    /** Hard cap on a single command */
    maxRunMs: number
    pollMs: number
}

export const DEFAULT_TIMINGS: RunnerTimings = {
    idleQuietMs: 400,
    idleWaitMs: 8000,
    doneQuietMs: 800,
    inputQuietMs: 1000,
    timeoutMs: 60_000,
    inputWaitMs: 10 * 60_000,
    maxRunMs: 15 * 60_000,
    pollMs: 100,
}

/** A running command that seems to be waiting for the user to type something */
export interface InputRequest {
    /** The text before the cursor, e.g. `[sudo] password for alice:` */
    prompt: string
    /** Looks like it asks for a password/secret: mask it, never record it */
    secret: boolean
    /** A yes/no question */
    confirm: boolean
}

const SECRET_PROMPT =
    /\bpass(word|phrase|code)?\b|\bPIN\b|token|secret|one[- ]time|OTP|verification code|2FA|credentials/i
const CONFIRM_PROMPT =
    /\[\s*y(es)?\s*\/\s*n(o)?\s*\]|\(\s*y(es)?\s*\/\s*n(o)?\s*\)|\byes\/no\b|continue\?|proceed\?|are you sure/i

/**
 * Is a running command waiting for input? True when output has been quiet for
 * a while and the cursor sits after text that is not the shell prompt.
 */
export function detectInputRequest(
    cursor: Pick<CursorState, 'before' | 'after'>,
    quietMs: number,
    timings: Pick<RunnerTimings, 'inputQuietMs'>,
    knownPrompt?: string,
): InputRequest | null {
    const prompt = cursor.before.trim()
    if (!prompt || quietMs < timings.inputQuietMs) {
        return null
    }
    if (isPromptLike(cursor, knownPrompt) && !SECRET_PROMPT.test(prompt)) {
        return null
    }
    return {
        prompt: prompt.slice(-200),
        secret: SECRET_PROMPT.test(prompt),
        confirm: CONFIRM_PROMPT.test(prompt),
    }
}

export interface RunHooks {
    /** Called when the command starts or stops waiting for input */
    onInputRequest?: (request: InputRequest | null) => void
}

export type RunStatus = 'completed' | 'timeout' | 'stopped'

export interface RunResult {
    status: RunStatus
    output: string
    /** Why capture ended early, if it did */
    note?: string
    durationMs: number
    /** A full-screen program (vim, top, less) took over the terminal */
    fullScreen?: boolean
}

export type RunnerErrorCode = 'not-writable' | 'alt-screen' | 'busy' | 'stopped'

export class RunnerError extends Error {
    code: RunnerErrorCode
    constructor(code: RunnerErrorCode, message: string) {
        super(message)
        this.name = 'RunnerError'
        this.code = code
    }
}

const PROMPT_END = /[$#%>❯λ»]\s{0,2}$/

/**
 * Does the cursor sit at a shell prompt? Text after the cursor is allowed only
 * when it is separated by a gap (zsh RPROMPT).
 */
export function isPromptLike(
    cursor: Pick<CursorState, 'before' | 'after'>,
    knownPrompt?: string,
): boolean {
    const after = cursor.after.replace(/\s+$/, '')
    if (after && !/^\s{2,}\S/.test(cursor.after)) {
        return false
    }
    const before = cursor.before.replace(/\s+$/, '')
    if (!before) {
        return false
    }
    if (knownPrompt && before === knownPrompt.replace(/\s+$/, '')) {
        return true
    }
    return PROMPT_END.test(cursor.before)
}

/** Joins soft-wrapped rows into logical lines */
export function joinRows(rows: TerminalRow[]): string[] {
    const lines: string[] = []
    for (const row of rows) {
        if (row.wrapped && lines.length) {
            lines[lines.length - 1] += row.text
        } else {
            lines.push(row.text)
        }
    }
    return lines.map(l => l.replace(/\s+$/, ''))
}

/** Second line of a two-line prompt (kali/powerlevel/pure style) */
export function isTwoLinePrompt(prompt: string): boolean {
    return /^\s*[└╰❯]/.test(prompt)
}

/**
 * Output of a command from the logical lines starting at the command's
 * prompt line. Drops the echoed command (one line per command line) and,
 * when `endsAtPrompt`, the trailing prompt (two lines for two-line prompts).
 */
export function extractOutput(
    lines: string[],
    command: string,
    prompt: string,
    endsAtPrompt: boolean,
): string {
    const echoLines = 1 + (command.match(/\n/g)?.length ?? 0)
    let body = lines.slice(echoLines)
    if (endsAtPrompt && body.length) {
        body = body.slice(0, -1)
        if (isTwoLinePrompt(prompt) && body.length) {
            body = body.slice(0, -1)
        }
    }
    while (body.length && !body[body.length - 1]?.trim()) {
        body.pop()
    }
    while (body.length && !body[0]?.trim()) {
        body.shift()
    }
    return body.join('\n')
}

const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms))

export class CommandRunner {
    private term: TerminalAccess
    private t: RunnerTimings
    private now: () => number
    private lastInputAt = 0

    constructor(
        term: TerminalAccess,
        timings: Partial<RunnerTimings> = {},
        now: () => number = Date.now,
    ) {
        this.term = term
        this.t = { ...DEFAULT_TIMINGS, ...timings }
        this.now = now
    }

    /** Throws a RunnerError when the terminal can't take a command right now */
    checkUsable(): void {
        if (!this.term.isWritable()) {
            throw new RunnerError('not-writable', 'The shell is not connected.')
        }
        if (this.term.isAlternateScreen()) {
            throw new RunnerError(
                'alt-screen',
                'A full-screen program (like vim, less or top) is open in the terminal. Close it, then try again.',
            )
        }
    }

    /** Waits until the shell shows a prompt and has been quiet for a moment */
    async waitForIdle(signal?: AbortSignal): Promise<CursorState> {
        const start = this.now()
        for (;;) {
            if (signal?.aborted) {
                throw new RunnerError('stopped', 'Stopped.')
            }
            this.checkUsable()
            const cursor = this.term.cursor()
            const quiet = this.now() - this.term.lastOutputAt()
            if (quiet >= this.t.idleQuietMs && isPromptLike(cursor)) {
                return cursor
            }
            if (this.now() - start > this.t.idleWaitMs) {
                throw new RunnerError(
                    'busy',
                    'The shell does not look ready: there is no prompt at the cursor, or something is still running. Finish or clear the current command line, then try again.',
                )
            }
            await sleep(this.t.pollMs)
        }
    }

    /** Answers a running command's prompt (the caller adds `\r` for Enter) */
    sendInput(data: string): void {
        this.lastInputAt = this.now()
        this.term.type(data)
    }

    async run(
        command: string,
        signal?: AbortSignal,
        hooks: RunHooks = {},
    ): Promise<RunResult> {
        const ready = await this.waitForIdle(signal)
        const prompt = ready.before
        const marker = this.term.markCursorLine()
        // the marker follows its row when scrollback is trimmed; once the row
        // itself is trimmed away (huge output, `clear`), capture from the top
        const startRow = () =>
            marker ? (marker.isDisposed ? -1 : marker.line) : ready.row
        const sentAt = this.now()

        const capture = (endsAtPrompt: boolean): string => {
            const cursor = this.term.cursor()
            const from = Math.max(0, Math.min(startRow(), cursor.row))
            const rows = this.term.readRows(from, cursor.row + 1)
            return extractOutput(joinRows(rows), command, prompt, endsAtPrompt)
        }

        const finish = (
            status: RunStatus,
            endsAtPrompt: boolean,
            note?: string,
        ): RunResult => {
            const output = capture(endsAtPrompt)
            marker?.dispose()
            return { status, output, note, durationMs: this.now() - sentAt }
        }

        let waiting: InputRequest | null = null
        let waitingSince = 0
        const setWaiting = (request: InputRequest | null) => {
            if (request?.prompt === waiting?.prompt) {
                return
            }
            waiting = request
            waitingSince = request ? this.now() : 0
            hooks.onInputRequest?.(request)
        }
        const finishRun = (
            status: RunStatus,
            endsAtPrompt: boolean,
            note?: string,
        ): RunResult => {
            setWaiting(null)
            return finish(status, endsAtPrompt, note)
        }

        this.term.submit(command)

        for (;;) {
            await sleep(this.t.pollMs)
            const now = this.now()
            if (signal?.aborted) {
                return finishRun(
                    'stopped',
                    false,
                    'Stopped before it finished.',
                )
            }
            if (this.term.isAlternateScreen()) {
                return {
                    ...finishRun(
                        'timeout',
                        false,
                        'A full-screen program took over the terminal; capture stopped.',
                    ),
                    fullScreen: true,
                }
            }
            const last = this.term.lastOutputAt()
            const cursor = this.term.cursor()
            if (
                last > sentAt &&
                now - last >= this.t.doneQuietMs &&
                cursor.row > startRow() &&
                isPromptLike(cursor, prompt) &&
                !detectInputRequest(cursor, now - last, this.t, prompt)?.secret
            ) {
                return finishRun('completed', true)
            }
            // input prompts only count once something was printed after the
            // command line (the echoed command itself sits on the start row)
            setWaiting(
                last > sentAt &&
                    (cursor.row > startRow() ||
                        !cursor.before.trim().endsWith(command.trim()))
                    ? detectInputRequest(cursor, now - last, this.t, prompt)
                    : null,
            )
            if (waiting) {
                if (now - waitingSince >= this.t.inputWaitMs) {
                    return finishRun(
                        'timeout',
                        false,
                        `Waited ${Math.round(this.t.inputWaitMs / 60_000)} min for input; the command may still be waiting.`,
                    )
                }
                continue
            }
            const active = Math.max(sentAt, last, this.lastInputAt)
            if (now - active >= this.t.timeoutMs) {
                return finishRun(
                    'timeout',
                    false,
                    `No output for ${Math.round(this.t.timeoutMs / 1000)}s and no prompt; the command may still be running.`,
                )
            }
            if (now - sentAt >= this.t.maxRunMs) {
                return finishRun(
                    'timeout',
                    false,
                    `Still running after ${Math.round(this.t.maxRunMs / 60_000)} min; capture stopped.`,
                )
            }
        }
    }
}
