import type { DbAdapter, DbConsoleInfo, DbSessionInfo } from './types'
import {
    deleteWebDbSession,
    getWebDbSchema,
    getWebDbTableStructure,
    listWebDbDatabases,
    listWebDbTables,
    runWebDbQuery,
    switchWebDbDatabase,
    WebDbApiError,
} from './webDbApi'

const ENGINE_LABELS: Record<DbSessionInfo['kind'], string> = {
    MySql: 'MySQL',
    Postgres: 'PostgreSQL',
}

const MAX_ROWS = 500

// A 404 mid-session means the gateway dropped it (idle timeout or closed elsewhere)
function explain(e: unknown): never {
    if (e instanceof WebDbApiError && e.status === 404) {
        throw new Error(
            'This database session has ended (it may have been idle for too long). Open the target again to start a new one.',
        )
    }
    throw e
}

function consoleInfo(session: DbSessionInfo): DbConsoleInfo {
    const label = ENGINE_LABELS[session.kind] ?? session.kind
    const location = session.schema
        ? `${session.database}.${session.schema}`
        : session.database
    return {
        name: session.target_name,
        engine: session.kind,
        engineLabel: session.server_version ?? label,
        subtitle: `${label} · ${location} · queries are logged`,
        database: session.database,
        schema: session.schema,
        production: session.production,
        local: false,
        historyKey: `warpgate:dbHistory:${session.target_name}`,
    }
}

export function createRemoteAdapter(session: DbSessionInfo): DbAdapter {
    let closed = false
    let info = consoleInfo(session)

    return {
        get info() {
            return info
        },
        ai: {
            sessionId: session.id,
            engine: session.kind === 'MySql' ? 'mysql' : 'postgres',
            serverVersion: session.server_version,
        },
        listTables: () => listWebDbTables(session.id).catch(explain),
        listDatabases: () => listWebDbDatabases(session.id).catch(explain),
        async switchDatabase(database) {
            info = consoleInfo(
                await switchWebDbDatabase(session.id, database).catch(explain),
            )
        },
        schemaOverview: () => getWebDbSchema(session.id).catch(explain),
        tableStructure: (name, schema) =>
            getWebDbTableStructure(session.id, name, schema).catch(explain),
        query: (sql, options) =>
            runWebDbQuery(session.id, {
                sql,
                confirm: options?.confirm || undefined,
                max_rows: MAX_ROWS,
            }).catch(explain),
        async close() {
            if (closed) {
                return
            }
            closed = true
            try {
                await deleteWebDbSession(session.id)
            } catch {
                // already gone
            }
        },
    }
}
