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

export interface RemoteAdapterOptions {
    /**
     * Opens a new connection when the gateway has dropped the session (idle
     * timeout, restart); calls are then retried once on it. Without it, a
     * dropped session is an error.
     */
    reconnect?: (database: string) => Promise<DbSessionInfo>
}

export function createRemoteAdapter(
    initial: DbSessionInfo,
    options: RemoteAdapterOptions = {},
): DbAdapter {
    let closed = false
    let session = initial
    let info = consoleInfo(session)
    let reconnecting: Promise<void> | null = null

    function reconnect(open: (database: string) => Promise<DbSessionInfo>) {
        reconnecting ??= open(session.database)
            .then(next => {
                session = next
                info = consoleInfo(next)
            })
            .finally(() => {
                reconnecting = null
            })
        return reconnecting
    }

    /** Runs `call` on the session, on a new one if the gateway dropped it */
    async function withSession<T>(
        call: (id: string) => Promise<T>,
    ): Promise<T> {
        try {
            return await call(session.id)
        } catch (e) {
            if (
                options.reconnect &&
                !closed &&
                e instanceof WebDbApiError &&
                e.status === 404
            ) {
                await reconnect(options.reconnect)
                return await call(session.id).catch(explain)
            }
            return explain(e)
        }
    }

    return {
        get info() {
            return info
        },
        get ai() {
            return {
                sessionId: session.id,
                engine: session.kind === 'MySql' ? 'mysql' : 'postgres',
                serverVersion: session.server_version,
            } as const
        },
        listTables: () => withSession(listWebDbTables),
        listDatabases: () => withSession(listWebDbDatabases),
        async switchDatabase(database) {
            const next = await withSession(id =>
                switchWebDbDatabase(id, database),
            )
            session = next
            info = consoleInfo(next)
        },
        schemaOverview: () => withSession(getWebDbSchema),
        tableStructure: (name, schema) =>
            withSession(id => getWebDbTableStructure(id, name, schema)),
        query: (sql, queryOptions) =>
            withSession(id =>
                runWebDbQuery(id, {
                    sql,
                    confirm: queryOptions?.confirm || undefined,
                    max_rows: MAX_ROWS,
                }),
            ),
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
