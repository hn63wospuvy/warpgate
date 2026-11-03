// Conversation context for the AI assistant: keeps the structured turn list
// and builds the (compacted, size-capped) `history` sent with each request.
// Pure module: only type imports, no DOM, so it runs under plain Node.

import type { AiEnvironment, AiExecutionResult, AiTurn } from '../../lib/ai'

/** A turn as stored by the client (outputs are kept untruncated, up to a cap) */
export type ContextTurn =
    | { kind: 'user'; text: string }
    | { kind: 'assistant'; text: string; commands: string[] }
    | { kind: 'execution'; results: AiExecutionResult[] }

export interface HistoryOptions {
    /** Most recent rounds sent verbatim */
    verbatimRounds: number
    /** Total serialized size budget for `history` (characters) */
    budget: number
    /** Upper bound on history entries */
    maxEntries: number
    /** Per-command output truncation */
    headLines: number
    tailLines: number
    maxOutputChars: number
    /** false: outputs are replaced by a placeholder (admin setting) */
    sendOutput: boolean
}

export const DEFAULT_HISTORY_OPTIONS: HistoryOptions = {
    verbatimRounds: 3,
    budget: 24 * 1024,
    maxEntries: 40,
    headLines: 30,
    tailLines: 50,
    maxOutputChars: 4096,
    sendOutput: true,
}

export const WITHHELD_OUTPUT = '[output withheld by admin setting]'

/** Hard cap on what is stored per command, before any request-time truncation */
export const STORED_OUTPUT_CAP = 64 * 1024

const GOAL_MAX = 4000
const SCREEN_MAX = 6000

/**
 * Head + tail truncation: keeps the first `head` and last `tail` lines, then
 * enforces a character cap (keeping both ends) for very long lines.
 */
export function truncateOutput(
    output: string,
    head = DEFAULT_HISTORY_OPTIONS.headLines,
    tail = DEFAULT_HISTORY_OPTIONS.tailLines,
    maxChars = DEFAULT_HISTORY_OPTIONS.maxOutputChars,
): string {
    let lines = output.replace(/\r\n?/g, '\n').split('\n')
    while (lines.length && lines[lines.length - 1]?.trim() === '') {
        lines.pop()
    }
    if (lines.length > head + tail) {
        const omitted = lines.length - head - tail
        lines = [
            ...lines.slice(0, head),
            `[… ${omitted} lines omitted …]`,
            ...lines.slice(lines.length - tail),
        ]
    }
    let text = lines.join('\n')
    if (text.length > maxChars) {
        const marker = `\n[… ${text.length - maxChars} characters omitted …]\n`
        const keep = Math.max(0, maxChars - marker.length)
        const headChars = Math.floor(keep * 0.4)
        const tailChars = keep - headChars
        text =
            text.slice(0, headChars) +
            marker +
            text.slice(text.length - tailChars)
    }
    return text
}

function clip(text: string, max: number): string {
    return text.length > max ? `${text.slice(0, max - 1)}…` : text
}

function lastMeaningfulLine(output: string): string | null {
    const lines = output.split('\n')
    for (let i = lines.length - 1; i >= 0; i--) {
        const line = lines[i]?.trim()
        if (line && !line.startsWith('[…')) {
            return line
        }
    }
    return null
}

function countLines(output: string): number {
    const trimmed = output.replace(/\s+$/, '')
    return trimmed ? trimmed.split('\n').length : 0
}

/** "cmd → completed, 12 lines, last: …" */
export function outcomeLine(
    result: AiExecutionResult,
    sendOutput: boolean,
): string {
    const parts: string[] = [result.status]
    if (result.exit_code !== undefined) {
        parts.push(`exit ${result.exit_code}`)
    }
    if (result.status === 'completed' || result.status === 'timeout') {
        if (!sendOutput) {
            parts.push('output withheld')
        } else {
            const n = countLines(result.output)
            if (n === 0) {
                parts.push('no output')
            } else {
                parts.push(`${n} line${n === 1 ? '' : 's'}`)
                const last = lastMeaningfulLine(result.output)
                if (last) {
                    parts.push(`last: "${clip(last, 100)}"`)
                }
            }
        }
    }
    return `$ ${clip(result.command, 160)} → ${parts.join(', ')}`
}

/**
 * Splits turns into rounds. A round is everything up to and including an
 * assistant reply (the inputs that led to it, then the reply); trailing turns
 * without a reply yet form the last round.
 */
export function splitRounds(turns: ContextTurn[]): ContextTurn[][] {
    const rounds: ContextTurn[][] = []
    let current: ContextTurn[] = []
    for (const turn of turns) {
        current.push(turn)
        if (turn.kind === 'assistant') {
            rounds.push(current)
            current = []
        }
    }
    if (current.length) {
        rounds.push(current)
    }
    return rounds
}

/** One summary line per turn of an old round */
export function summarizeRound(
    round: ContextTurn[],
    sendOutput: boolean,
): string {
    const lines: string[] = []
    for (const turn of round) {
        if (turn.kind === 'user') {
            lines.push(
                `User asked: ${clip(turn.text.replace(/\s+/g, ' '), 200)}`,
            )
        } else if (turn.kind === 'assistant') {
            let line = `Assistant: ${clip(turn.text.replace(/\s+/g, ' '), 200)}`
            if (turn.commands.length) {
                line += ` (proposed ${turn.commands.length} command${turn.commands.length === 1 ? '' : 's'})`
            }
            lines.push(line)
        } else {
            for (const r of turn.results) {
                lines.push(outcomeLine(r, sendOutput))
            }
        }
    }
    return lines.join('\n')
}

function verbatimTurn(turn: ContextTurn, o: HistoryOptions): AiTurn {
    if (turn.kind !== 'execution') {
        return turn
    }
    return {
        kind: 'execution',
        results: turn.results.map(r => ({
            ...r,
            output:
                r.status === 'skipped' || r.status === 'rejected'
                    ? ''
                    : o.sendOutput
                      ? truncateOutput(
                            r.output,
                            o.headLines,
                            o.tailLines,
                            o.maxOutputChars,
                        )
                      : WITHHELD_OUTPUT,
        })),
    }
}

function size(turns: AiTurn[]): number {
    return JSON.stringify(turns).length
}

/**
 * Builds the `history` for a request: the last `verbatimRounds` rounds as-is
 * (outputs truncated), older rounds compacted into summary turns. When over
 * budget, verbatim rounds are compacted oldest-first, then the oldest
 * summaries are dropped.
 */
export function buildHistory(
    turns: ContextTurn[],
    options: Partial<HistoryOptions> = {},
): AiTurn[] {
    const o = { ...DEFAULT_HISTORY_OPTIONS, ...options }
    const rounds = splitRounds(turns)
    // per round: verbatim or summarized; `first` = index of the oldest kept round
    const verbatim = rounds.map((_, i) => i >= rounds.length - o.verbatimRounds)
    let first = 0
    let outputChars = o.maxOutputChars

    const render = (): AiTurn[] => {
        const out: AiTurn[] = []
        if (first) {
            out.push({
                kind: 'summary',
                text: `[${first} earlier round${first === 1 ? '' : 's'} omitted]`,
            })
        }
        // consecutive summaries are merged into one entry
        let pending: string[] = []
        const flush = () => {
            if (pending.length) {
                out.push({ kind: 'summary', text: pending.join('\n') })
                pending = []
            }
        }
        for (let i = first; i < rounds.length; i++) {
            const round = rounds[i] ?? []
            if (verbatim[i]) {
                flush()
                const opts = { ...o, maxOutputChars: outputChars }
                out.push(...round.map(t => verbatimTurn(t, opts)))
            } else {
                pending.push(summarizeRound(round, o.sendOutput))
            }
        }
        flush()
        return out
    }

    let history = render()
    while (size(history) > o.budget || history.length > o.maxEntries) {
        // compact verbatim rounds oldest-first; the newest round stays
        // verbatim (it is what the AI has to assess)
        const idx = verbatim.findIndex(
            (v, i) => v && i >= first && i < rounds.length - 1,
        )
        if (idx >= 0) {
            verbatim[idx] = false
        } else if (first < rounds.length - 1) {
            first++
        } else if (outputChars > 512) {
            outputChars = Math.floor(outputChars / 2)
        } else {
            break
        }
        history = render()
    }
    return history
}

/** Conversation turn log */
export class ConversationContext {
    turns: ContextTurn[] = []

    addUser(text: string): void {
        this.turns.push({ kind: 'user', text })
    }

    addAssistant(text: string, commands: string[]): void {
        this.turns.push({ kind: 'assistant', text, commands })
    }

    addExecution(results: AiExecutionResult[]): void {
        if (!results.length) {
            return
        }
        this.turns.push({
            kind: 'execution',
            results: results.map(r => ({
                ...r,
                output:
                    r.output.length > STORED_OUTPUT_CAP
                        ? truncateOutput(r.output, 200, 400, STORED_OUTPUT_CAP)
                        : r.output,
            })),
        })
    }

    /**
     * History for the next request. A new user message is the request's
     * `goal`, so it is not repeated in the history.
     */
    history(
        options: Partial<HistoryOptions> = {},
        excludeTrailingUser = true,
    ): AiTurn[] {
        let turns = this.turns
        const last = turns[turns.length - 1]
        if (excludeTrailingUser && last?.kind === 'user') {
            turns = turns.slice(0, -1)
        }
        return buildHistory(turns, options)
    }

    /** The goal is the latest user message */
    goal(): string {
        for (let i = this.turns.length - 1; i >= 0; i--) {
            const t = this.turns[i]
            if (t?.kind === 'user') {
                return clip(t.text, GOAL_MAX)
            }
        }
        return ''
    }

    clear(): void {
        this.turns = []
    }
}

export interface PromptInfo {
    user?: string
    host?: string
    path?: string
}

/**
 * Best-effort user/host/path from a shell prompt line, e.g.
 * `alice@web-01:~/app$`, `[root@db1 /etc]#`, `bob@box ~ %`,
 * `┌──(kali㉿kali)-[~/x]`.
 */
export function parsePrompt(line: string): PromptInfo {
    const text = line.trim()
    const patterns: RegExp[] = [
        // user@host:path$
        /([a-z_][\w.-]*)@([\w.-]+):\s*([~/][^\s$#%>]*)?\s*[$#%>]?$/i,
        // [user@host path]$
        /\[([a-z_][\w.-]*)@([\w.-]+)(?:\s+([~/]?[^\]]*))?\]\s*[$#%>]?$/i,
        // kali: (user㉿host)-[path]
        /\(([a-z_][\w.-]*)[㉿@]([\w.-]+)\)-\[([^\]]*)\]/i,
        // user@host path %
        /([a-z_][\w.-]*)@([\w.-]+)\s+([~/]\S*)?\s*[$#%>]?$/i,
        // host:path$ (no user, e.g. Alpine's default)
        /^()([\w.-]+):([~/]\S*)\s*[$#%>]$/i,
        // user@host$
        /([a-z_][\w.-]*)@([\w.-]+)\s*[$#%>]$/i,
    ]
    for (const re of patterns) {
        const m = re.exec(text)
        if (m) {
            const info: PromptInfo = { host: m[2] }
            if (m[1]) {
                info.user = m[1]
            }
            const path = m[3]?.trim()
            if (path) {
                info.path = path
            }
            return info
        }
    }
    return {}
}

export function buildEnvironment(input: {
    targetName?: string | null
    cwd?: string | null
    promptLine?: string | null
}): AiEnvironment {
    const env: AiEnvironment = {}
    if (input.targetName) {
        env.target_name = input.targetName
    }
    const prompt = input.promptLine ? parsePrompt(input.promptLine) : {}
    if (prompt.user) {
        env.user = prompt.user
    }
    if (prompt.host) {
        env.host = prompt.host
    }
    const cwd = input.cwd ?? prompt.path
    if (cwd) {
        env.cwd = cwd
    }
    return env
}

/** Last `maxLines` lines of the terminal, trailing blank lines dropped, capped */
export function buildScreen(
    lines: string[],
    maxLines = 60,
    maxChars = SCREEN_MAX,
): string | undefined {
    const all = lines.map(l => l.replace(/\s+$/, ''))
    while (all.length && !all[all.length - 1]) {
        all.pop()
    }
    let text = all.slice(-maxLines).join('\n')
    if (text.length > maxChars) {
        text = text.slice(text.length - maxChars)
        const nl = text.indexOf('\n')
        if (nl >= 0 && nl < 200) {
            text = text.slice(nl + 1)
        }
    }
    return text.trim() ? text : undefined
}
