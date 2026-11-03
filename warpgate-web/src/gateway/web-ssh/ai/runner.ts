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
// - the output is the text between the command line and the new prompt.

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
}

export interface RunnerTimings {
    /** Quiet period before the shell counts as idle */
    idleQuietMs: number
    /** How long to wait for the shell to become idle before giving up */
    idleWaitMs: number
    /** Quiet period after which a command counts as finished */
    doneQuietMs: number
    timeoutMs: number
    pollMs: number
}

export const DEFAULT_TIMINGS: RunnerTimings = {
    idleQuietMs: 400,
    idleWaitMs: 8000,
    doneQuietMs: 800,
    timeoutMs: 60_000,
    pollMs: 100,
}

export type RunStatus = 'completed' | 'timeout' | 'stopped'

export interface RunResult {
    status: RunStatus
    output: string
    /** Why capture ended early, if it did */
    note?: string
    durationMs: number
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

    async run(command: string, signal?: AbortSignal): Promise<RunResult> {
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

        this.term.submit(command)

        for (;;) {
            await sleep(this.t.pollMs)
            const now = this.now()
            if (signal?.aborted) {
                return finish('stopped', false, 'Stopped before it finished.')
            }
            if (this.term.isAlternateScreen()) {
                return finish(
                    'timeout',
                    false,
                    'A full-screen program took over the terminal; capture stopped.',
                )
            }
            const last = this.term.lastOutputAt()
            const cursor = this.term.cursor()
            if (
                last > sentAt &&
                now - last >= this.t.doneQuietMs &&
                cursor.row > startRow() &&
                isPromptLike(cursor, prompt)
            ) {
                return finish('completed', true)
            }
            if (now - sentAt >= this.t.timeoutMs) {
                return finish(
                    'timeout',
                    false,
                    `No prompt after ${Math.round(this.t.timeoutMs / 1000)}s; the command may still be running.`,
                )
            }
        }
    }
}
