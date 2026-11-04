// Client for the AI assistant endpoints of the gateway API. Hand-written
// because the generated OpenAPI client does not include them yet.

const API_BASE = '/@warpgate/api'

export type AiRisk = 'safe' | 'caution' | 'destructive'
export type AiExecutionStatus = 'completed' | 'timeout' | 'skipped' | 'rejected'

const RISKS: readonly AiRisk[] = ['safe', 'caution', 'destructive']

export interface AiModelInfo {
    provider_id: string
    provider_name: string
    model: string
}

export interface AiAvailability {
    enabled: boolean
    allow_auto_run: boolean
    send_terminal_output: boolean
    models: AiModelInfo[]
}

export interface AiExecutionResult {
    command: string
    status: AiExecutionStatus
    output: string
    exit_code?: number
}

export type AiTurn =
    | { kind: 'user'; text: string }
    | { kind: 'assistant'; text: string; commands: string[] }
    | { kind: 'execution'; results: AiExecutionResult[] }
    | { kind: 'summary'; text: string }

export interface AiEnvironment {
    target_name?: string
    user?: string
    host?: string
    cwd?: string
    shell?: string
    os?: string
}

export interface AiAssistRequest {
    provider_id: string
    model: string
    web_ssh_session_id: string
    goal: string
    history: AiTurn[]
    environment: AiEnvironment
    screen?: string
    mode: 'manual' | 'auto'
}

export interface AiProposedCommand {
    command: string
    explanation: string
    risk: AiRisk
    interactive: boolean
}

export interface AiAssistResponse {
    message: string
    commands: AiProposedCommand[]
    done: boolean
    usage?: { input_tokens?: number; output_tokens?: number }
}

export class AiError extends Error {
    constructor(
        readonly status: number,
        message: string,
    ) {
        super(message)
        this.name = 'AiError'
    }
}

async function errorFromResponse(response: Response): Promise<AiError> {
    let text = ''
    try {
        text = await response.text()
    } catch {
        // ignore
    }
    let message = ''
    if (text) {
        try {
            const parsed = JSON.parse(text)
            if (parsed && typeof parsed.message === 'string') {
                message = parsed.message
            }
        } catch {
            // plain text body
        }
        if (!message && text.length < 300) {
            message = text
        }
    }
    if (!message) {
        message = defaultMessage(response.status, response.statusText)
    }
    return new AiError(response.status, message)
}

function defaultMessage(status: number, statusText: string): string {
    switch (status) {
        case 401:
            return 'Your session has expired. Log in again.'
        case 403:
            return 'The AI assistant is disabled or this model is not allowed.'
        case 404:
            return 'This terminal session was not found.'
        case 429:
            return 'Too many AI requests. Wait a moment and try again.'
        default:
            return `${status} ${statusText || 'Request failed'}`
    }
}

export async function getAiModels(
    signal?: AbortSignal,
): Promise<AiAvailability> {
    const response = await fetch(`${API_BASE}/ai/models`, {
        credentials: 'same-origin',
        signal,
    })
    if (!response.ok) {
        throw await errorFromResponse(response)
    }
    const body = (await response.json()) as Partial<AiAvailability>
    return {
        enabled: !!body.enabled,
        allow_auto_run: !!body.allow_auto_run,
        send_terminal_output: !!body.send_terminal_output,
        models: Array.isArray(body.models) ? body.models : [],
    }
}

export async function aiAssist(
    request: AiAssistRequest,
    signal?: AbortSignal,
): Promise<AiAssistResponse> {
    const response = await fetch(`${API_BASE}/ai/assist`, {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(request),
        signal,
    })
    if (!response.ok) {
        throw await errorFromResponse(response)
    }
    const body = (await response.json()) as Partial<AiAssistResponse>
    return {
        message: typeof body.message === 'string' ? body.message : '',
        commands: Array.isArray(body.commands)
            ? body.commands
                  .filter(c => c && typeof c.command === 'string')
                  .map(c => ({
                      command: c.command,
                      explanation: c.explanation ?? '',
                      risk: RISKS.includes(c.risk) ? c.risk : 'caution',
                      interactive: !!c.interactive,
                  }))
            : [],
        done: !!body.done,
        usage: body.usage,
    }
}

// --- database console: AI query ------------------------------------------

export type AiSqlEngine = 'mysql' | 'postgres' | 'sqlite'

export interface AiSqlRun {
    sql: string
    status: 'rows' | 'ok' | 'error'
    message?: string
    row_count?: number
    rows_affected?: number
    truncated?: boolean
    columns?: string[]
    /** First rows as TSV; the server only forwards it when output sharing is on */
    sample?: string
}

export type AiSqlTurn =
    | { kind: 'user'; text: string }
    | { kind: 'assistant'; text: string; sql?: string }
    | ({ kind: 'run' } & AiSqlRun)

export interface AiSqlRequest {
    provider_id: string
    model: string
    session_id: string
    engine: AiSqlEngine
    /** Absent to have the AI assess the last run */
    question?: string
    history: AiSqlTurn[]
    server_version?: string
    database?: string
    current_schema?: string
    schema?: string
    editor_sql?: string
    open_table?: string
    open_table_columns?: string
    open_schemas?: string[]
}

export interface AiSqlResponse {
    message: string
    sql: string | null
    /** Warpgate's own classification of `sql` */
    read_only: boolean
}

export async function aiSql(
    request: AiSqlRequest,
    signal?: AbortSignal,
): Promise<AiSqlResponse> {
    const response = await fetch(`${API_BASE}/ai/sql`, {
        method: 'POST',
        credentials: 'same-origin',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(request),
        signal,
    })
    if (!response.ok) {
        throw await errorFromResponse(response)
    }
    const body = (await response.json()) as Partial<AiSqlResponse>
    return {
        message: typeof body.message === 'string' ? body.message : '',
        sql: typeof body.sql === 'string' && body.sql.trim() ? body.sql : null,
        read_only: !!body.read_only,
    }
}
