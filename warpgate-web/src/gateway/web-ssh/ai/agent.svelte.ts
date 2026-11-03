// Conversation state and the agent loop of the AI assistant panel.
//
// Loop: the user asks → the AI proposes commands → they run (on click, or
// automatically in Auto mode) → once every command of the proposal is
// settled, the results go back to the AI (same goal) so it can assess them
// and propose next steps. The loop ends when the AI says it's done, the user
// presses Stop, a proposal needs approval, or after MAX_AUTO_ROUNDS
// automatic rounds (the user can continue).

import {
    AiError,
    type AiExecutionResult,
    type AiExecutionStatus,
    type AiModelInfo,
    aiAssist,
} from 'gateway/lib/ai'
import { buildEnvironment, buildScreen, ConversationContext } from './context'
import {
    autoRunBlocker,
    escalateInteractive,
    escalateRisk,
    hasHiddenCharacters,
    type Risk,
} from './risk'
import { CommandRunner, RunnerError, type TerminalAccess } from './runner'

export const MAX_AUTO_ROUNDS = 8

export type CardStatus =
    | 'pending'
    | 'confirm'
    | 'running'
    | 'completed'
    | 'timeout'
    | 'stopped'
    | 'skipped'
    | 'rejected'

export interface CommandCard {
    id: number
    command: string
    explanation: string
    risk: Risk
    /** What the server said, when the client escalated it */
    serverRisk: Risk
    interactive: boolean
    /** Why Auto mode may not run this one by itself (null: it may) */
    autoBlock: string | null
    /** Has control/invisible characters: shown escaped, never sent */
    hidden: boolean
    status: CardStatus
    output?: string
    note?: string
    /** Why the command could not be started (it stays pending) */
    error?: string
    durationMs?: number
}

export type AutoPause = 'approval' | 'limit' | 'hold' | null

export type Entry =
    | { id: number; kind: 'user'; text: string }
    | {
          id: number
          kind: 'assistant'
          text: string
          done: boolean
          cards: CommandCard[]
          /** Results were added to the context */
          reported: boolean
          /** Why Auto mode didn't run this proposal */
          autoPause: AutoPause
      }
    | {
          id: number
          kind: 'notice'
          tone: 'info' | 'error'
          text: string
          retry?: boolean
      }

export type AssistantEntry = Extract<Entry, { kind: 'assistant' }>

export interface AgentHost {
    sessionId(): string | null
    model(): AiModelInfo | null
    auto(): boolean
    sendOutput(): boolean
    targetName(): string | null
    /** The active shell tab, if any */
    terminal(): { access: TerminalAccess; cwd: string | null } | null
}

const FINAL: CardStatus[] = [
    'completed',
    'timeout',
    'stopped',
    'skipped',
    'rejected',
]

/**
 * Auto mode only runs safe, non-interactive, "transparent" single commands
 * (see autoRunBlocker); everything else waits for a click.
 */
export function needsApproval(card: CommandCard): boolean {
    return card.autoBlock !== null || card.hidden
}

function resultStatus(status: CardStatus): AiExecutionStatus {
    switch (status) {
        case 'completed':
            return 'completed'
        case 'timeout':
        case 'stopped':
            return 'timeout'
        case 'rejected':
            return 'rejected'
        default:
            return 'skipped'
    }
}

let nextId = 1

export class AiAgent {
    entries: Entry[] = $state([])
    phase: 'idle' | 'thinking' | 'running' = $state('idle')
    /** The command currently running, for the status line */
    runningCommand: string | null = $state(null)

    private host: AgentHost
    private context = new ConversationContext()
    private autoRounds = 0
    private abort: AbortController | null = null
    /** The proposal "Run all" is working through (continues after a confirm) */
    private batch: AssistantEntry | null = null
    private batchAuto = false
    /** Bumped by stop()/reset() so stale async work can tell it was cancelled */
    private generation = 0

    constructor(host: AgentHost) {
        this.host = host
    }

    get busy(): boolean {
        return this.phase !== 'idle'
    }

    // --- user actions ---------------------------------------------------

    ask(text: string): void {
        const goal = text.trim()
        if (!goal || this.busy) {
            return
        }
        // unanswered proposals are recorded as skipped so the AI knows
        this.settleOpenProposals()
        this.entries.push({ id: nextId++, kind: 'user', text: goal })
        this.context.addUser(goal)
        this.autoRounds = 0
        this.holdNext = false
        void this.request()
    }

    stop(): void {
        this.generation++
        this.abort?.abort()
        this.abort = null
        this.batch = null
        if (this.phase !== 'idle') {
            this.notice('info', 'Stopped.')
        }
        this.phase = 'idle'
        this.runningCommand = null
    }

    reset(): void {
        this.stop()
        this.entries = []
        this.context.clear()
        this.autoRounds = 0
    }

    retry(): void {
        if (this.busy) {
            return
        }
        const last = this.entries[this.entries.length - 1]
        if (last?.kind === 'notice' && last.retry) {
            this.entries.pop()
        }
        void this.request()
    }

    /** Run one card (destructive ones go through a confirm step first) */
    run(entry: AssistantEntry, card: CommandCard): void {
        if (this.busy || card.status !== 'pending' || card.hidden) {
            return
        }
        if (card.risk === 'destructive') {
            card.status = 'confirm'
            return
        }
        void this.runBatch(entry, [card], false)
    }

    runAll(entry: AssistantEntry): void {
        if (this.busy) {
            return
        }
        this.autoRounds = 0
        void this.runBatch(entry, this.pendingCards(entry), false)
    }

    confirm(entry: AssistantEntry, card: CommandCard): void {
        if (this.busy || card.status !== 'confirm') {
            return
        }
        // the confirmation is the approval; run it, then carry on with the batch
        const rest =
            this.batch === entry
                ? this.pendingCards(entry).filter(c => c !== card)
                : []
        void this.runBatch(entry, [card, ...rest], this.batchAuto, true)
    }

    reject(entry: AssistantEntry, card: CommandCard): void {
        if (card.status !== 'confirm' && card.status !== 'pending') {
            return
        }
        card.status = card.status === 'confirm' ? 'rejected' : 'skipped'
        card.error = undefined
        if (this.batch === entry && !this.busy) {
            void this.runBatch(entry, this.pendingCards(entry), this.batchAuto)
            return
        }
        this.afterSettle(entry, false)
    }

    skip(entry: AssistantEntry, card: CommandCard): void {
        this.reject(entry, card)
    }

    /** After the automatic round limit: keep going */
    continueAuto(entry: AssistantEntry): void {
        if (this.busy) {
            return
        }
        this.autoRounds = 0
        entry.autoPause = null
        this.autoRounds++
        void this.runBatch(entry, this.pendingCards(entry), true)
    }

    // --- internals ------------------------------------------------------

    private notice(tone: 'info' | 'error', text: string, retry = false): void {
        this.entries.push({ id: nextId++, kind: 'notice', tone, text, retry })
    }

    private pendingCards(entry: AssistantEntry): CommandCard[] {
        return entry.cards.filter(
            c => c.status === 'pending' || c.status === 'confirm',
        )
    }

    private lastAssistant(): AssistantEntry | null {
        for (let i = this.entries.length - 1; i >= 0; i--) {
            const e = this.entries[i]
            if (e?.kind === 'assistant') {
                return e
            }
        }
        return null
    }

    private settleOpenProposals(): void {
        const entry = this.lastAssistant()
        if (!entry || entry.reported) {
            return
        }
        const ran = entry.cards.some(c => FINAL.includes(c.status))
        if (!ran) {
            // nothing was touched: the AI doesn't need to hear about it
            entry.reported = true
            return
        }
        for (const card of this.pendingCards(entry)) {
            card.status = 'skipped'
        }
        this.report(entry)
    }

    private report(entry: AssistantEntry): AiExecutionResult[] {
        entry.reported = true
        const results: AiExecutionResult[] = entry.cards.map(c => ({
            command: c.command,
            status: resultStatus(c.status),
            output:
                c.status === 'completed' ||
                c.status === 'timeout' ||
                c.status === 'stopped'
                    ? c.output || ''
                    : '',
        }))
        this.context.addExecution(results)
        return results
    }

    private async request(): Promise<void> {
        const model = this.host.model()
        const sessionId = this.host.sessionId()
        if (!model || !sessionId) {
            this.notice('error', 'No AI model is available.')
            return
        }
        const generation = this.generation
        const abort = new AbortController()
        this.abort = abort
        this.phase = 'thinking'

        const sendOutput = this.host.sendOutput()
        const term = this.host.terminal()
        let promptLine: string | null = null
        let screen: string | undefined
        try {
            promptLine = term?.access.cursor().before ?? null
            if (sendOutput && term) {
                screen = buildScreen(term.access.tailLines(80))
            }
        } catch {
            // terminal not ready: send without screen context
        }

        try {
            const response = await aiAssist(
                {
                    provider_id: model.provider_id,
                    model: model.model,
                    web_ssh_session_id: sessionId,
                    goal: this.context.goal(),
                    history: this.context.history({ sendOutput }),
                    environment: buildEnvironment({
                        targetName: this.host.targetName(),
                        cwd: term?.cwd,
                        promptLine,
                    }),
                    screen,
                    mode: this.host.auto() ? 'auto' : 'manual',
                },
                abort.signal,
            )
            if (generation !== this.generation) {
                return
            }
            this.phase = 'idle'
            this.abort = null
            this.receive(response.message, response.done, response.commands)
        } catch (e) {
            if (generation !== this.generation) {
                return
            }
            this.phase = 'idle'
            this.abort = null
            const message =
                e instanceof AiError || e instanceof Error
                    ? e.message
                    : String(e)
            this.notice('error', message || 'The AI request failed.', true)
        }
    }

    private receive(
        message: string,
        done: boolean,
        commands: {
            command: string
            explanation: string
            risk: string
            interactive: boolean
        }[],
    ): void {
        const cards: CommandCard[] = commands.map(c => {
            const serverRisk = (
                ['safe', 'caution', 'destructive'].includes(c.risk)
                    ? c.risk
                    : 'caution'
            ) as Risk
            const risk = escalateRisk(c.risk, c.command)
            const interactive = escalateInteractive(c.interactive, c.command)
            const hidden = hasHiddenCharacters(c.command)
            return {
                id: nextId++,
                command: c.command,
                explanation: c.explanation,
                risk,
                serverRisk,
                interactive,
                autoBlock: autoRunBlocker(c.command, risk, interactive),
                hidden,
                status: 'pending',
                error: hidden
                    ? 'Contains hidden control characters (shown as escapes), so it is never sent to the shell.'
                    : undefined,
            }
        })
        this.entries.push({
            id: nextId++,
            kind: 'assistant',
            text: message,
            done,
            cards,
            reported: cards.length === 0,
            autoPause: null,
        })
        this.context.addAssistant(
            message,
            cards.map(c => c.command),
        )
        // work on the reactive proxy from here on
        const entry = this.lastAssistant()
        if (!entry || !cards.length || !this.host.auto()) {
            return
        }
        if (entry.cards.some(needsApproval)) {
            entry.autoPause = 'approval'
            return
        }
        if (this.holdNext) {
            this.holdNext = false
            entry.autoPause = 'hold'
            return
        }
        if (this.autoRounds >= MAX_AUTO_ROUNDS) {
            entry.autoPause = 'limit'
            return
        }
        this.autoRounds++
        void this.runBatch(entry, this.pendingCards(entry), true)
    }

    /** Set after a timeout so the next proposal waits for the user */
    private holdNext = false

    private async runBatch(
        entry: AssistantEntry,
        cards: CommandCard[],
        auto: boolean,
        firstConfirmed = false,
    ): Promise<void> {
        if (!cards.length) {
            this.afterSettle(entry, false)
            return
        }
        const term = this.host.terminal()
        if (!term) {
            this.notice('error', 'There is no open shell to run commands in.')
            return
        }
        const generation = this.generation
        const abort = new AbortController()
        this.abort = abort
        this.batch = entry
        this.batchAuto = auto
        this.phase = 'running'
        const runner = new CommandRunner(term.access)
        let interactiveRan = false

        for (const [i, card] of cards.entries()) {
            if (generation !== this.generation) {
                return
            }
            if (card.status !== 'pending' && card.status !== 'confirm') {
                continue
            }
            if (card.hidden) {
                // what's displayed isn't what would be typed: never send it
                card.status = 'rejected'
                card.note = 'Not run: contains hidden control characters.'
                continue
            }
            if (auto && !this.host.auto()) {
                // Auto was switched off mid-batch: leave the rest to the user
                break
            }
            if (auto && needsApproval(card)) {
                // defence in depth: auto batches only ever hold approved-safe cards
                entry.autoPause = 'approval'
                break
            }
            const confirmed = firstConfirmed && i === 0
            if (card.risk === 'destructive' && !confirmed) {
                // stop here until the user confirms or cancels
                card.status = 'confirm'
                this.phase = 'idle'
                this.abort = null
                return
            }
            card.error = undefined
            card.status = 'running'
            this.runningCommand = card.command

            try {
                if (card.interactive) {
                    runner.checkUsable()
                    await runner.waitForIdle(abort.signal)
                    term.access.submit(card.command)
                    card.status = 'completed'
                    card.output = ''
                    card.note =
                        'Interactive: handed over to the terminal, output not captured.'
                    interactiveRan = true
                    break
                }
                const result = await runner.run(card.command, abort.signal)
                card.output = result.output
                card.note = result.note
                card.durationMs = result.durationMs
                card.status = result.status
                if (result.status === 'stopped') {
                    return
                }
                if (result.status === 'timeout') {
                    // stop the batch; the AI hears about it, but nothing else
                    // runs automatically until the user decides
                    for (const rest of this.pendingCards(entry)) {
                        rest.status = 'skipped'
                        rest.note =
                            'Not run: an earlier command did not finish.'
                    }
                    this.holdNext = true
                    break
                }
            } catch (e) {
                card.status = 'pending'
                if (e instanceof RunnerError && e.code === 'stopped') {
                    return
                }
                card.error = e instanceof Error ? e.message : String(e)
                if (generation === this.generation) {
                    this.phase = 'idle'
                    this.abort = null
                    this.runningCommand = null
                    this.batch = null
                }
                return
            }
        }

        if (generation !== this.generation) {
            return
        }
        this.phase = 'idle'
        this.abort = null
        this.runningCommand = null
        this.batch = null
        this.afterSettle(entry, interactiveRan)
    }

    /** Once every card is decided: report results and ask the AI to assess */
    private afterSettle(entry: AssistantEntry, interactiveRan: boolean): void {
        if (entry.reported || this.pendingCards(entry).length) {
            return
        }
        const results = this.report(entry)
        const anyRan = results.some(
            r => r.status === 'completed' || r.status === 'timeout',
        )
        const interactive =
            interactiveRan ||
            entry.cards.some(c => c.interactive && c.status === 'completed')
        if (!anyRan || entry.done) {
            return
        }
        if (interactive) {
            this.notice(
                'info',
                'An interactive command is running in the terminal. Ask again when you are done with it.',
            )
            return
        }
        void this.request()
    }
}
