// Typed client for the web database console endpoints. They aren't in the
// generated OpenAPI client yet, so this is a thin `fetch` wrapper.

import { apiErrorRedirectMiddleware } from 'common/apiErrorRedirect'
import type {
    DbQueryRequest,
    DbQueryResult,
    DbSchemaColumn,
    DbSessionInfo,
    DbTable,
    DbTableStructure,
} from './types'

const BASE = '/@warpgate/api'

export class WebDbApiError extends Error {
    constructor(
        readonly status: number,
        readonly body: string,
    ) {
        super(describeError(status, body))
        this.name = 'WebDbApiError'
    }
}

function describeError(status: number, body: string): string {
    let text = body.trim()
    try {
        const parsed = JSON.parse(text) as { message?: unknown }
        if (typeof parsed?.message === 'string') {
            text = parsed.message
        }
    } catch {
        // plain-text body
    }
    return text ? `${text} (HTTP ${status})` : `Request failed (HTTP ${status})`
}

async function request<T>(
    method: 'GET' | 'POST' | 'DELETE',
    path: string,
    body?: unknown,
): Promise<T> {
    const url = `${BASE}${path}`
    const response = await fetch(url, {
        method,
        credentials: 'same-origin',
        headers:
            body === undefined
                ? { Accept: 'application/json' }
                : {
                      Accept: 'application/json',
                      'Content-Type': 'application/json',
                  },
        body: body === undefined ? undefined : JSON.stringify(body),
    })
    if (!response.ok) {
        // Same login / MFA-setup redirects as the generated client
        await apiErrorRedirectMiddleware.post({ url, response })
        throw new WebDbApiError(response.status, await response.text())
    }
    if (response.status === 204) {
        return undefined as T
    }
    const text = await response.text()
    return (text ? JSON.parse(text) : undefined) as T
}

const sessionPath = (id: string) => `/web-db/sessions/${encodeURIComponent(id)}`

export function createWebDbSession(body: {
    target_name: string
    database?: string
}): Promise<DbSessionInfo> {
    return request('POST', '/web-db/sessions', body)
}

export function getWebDbSession(sessionId: string): Promise<DbSessionInfo> {
    return request('GET', sessionPath(sessionId))
}

export function deleteWebDbSession(sessionId: string): Promise<void> {
    return request('DELETE', sessionPath(sessionId))
}

export function listWebDbTables(sessionId: string): Promise<DbTable[]> {
    return request('GET', `${sessionPath(sessionId)}/tables`)
}

export function getWebDbTableStructure(
    sessionId: string,
    name: string,
    schema?: string | null,
): Promise<DbTableStructure> {
    const query = new URLSearchParams({ name })
    if (schema) {
        query.set('schema', schema)
    }
    return request('GET', `${sessionPath(sessionId)}/tables/structure?${query}`)
}

export function runWebDbQuery(
    sessionId: string,
    body: DbQueryRequest,
): Promise<DbQueryResult> {
    return request('POST', `${sessionPath(sessionId)}/query`, body)
}

export function listWebDbDatabases(sessionId: string): Promise<string[]> {
    return request('GET', `${sessionPath(sessionId)}/databases`)
}

export function switchWebDbDatabase(
    sessionId: string,
    database: string,
): Promise<DbSessionInfo> {
    return request('POST', `${sessionPath(sessionId)}/database`, { database })
}

export function getWebDbSchema(sessionId: string): Promise<DbSchemaColumn[]> {
    return request('GET', `${sessionPath(sessionId)}/schema`)
}
