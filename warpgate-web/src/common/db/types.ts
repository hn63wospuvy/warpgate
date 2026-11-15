// Shapes of the web database console API (see the gateway's `/web-db` endpoints).
// Field names match the wire format.

export type DbEngine = 'MySql' | 'Postgres' | 'Sqlite'

export interface DbSessionInfo {
    id: string
    target_name: string
    kind: 'MySql' | 'Postgres'
    database: string
    schema: string | null
    production: boolean
    server_version: string | null
}

export interface DbTable {
    name: string
    schema: string | null
    kind: 'table' | 'view'
    row_estimate: number | null
}

/** One column of a schema overview (every column of every table) */
export interface DbSchemaColumn {
    schema: string | null
    table: string
    column: string
    data_type: string
}

export interface DbColumn {
    name: string
    data_type: string
    nullable: boolean
    key: 'PK' | 'FK' | 'UNI' | null
    default: string | null
}

export interface DbTableStructure {
    name: string
    schema: string | null
    columns: DbColumn[]
}

export interface DbQueryRequest {
    sql: string
    confirm?: boolean
    max_rows?: number
}

export interface DbResultColumn {
    name: string
    data_type: string
}

export interface DbQueryResult {
    kind: 'rows' | 'ok' | 'needs_confirmation' | 'error'
    columns: DbResultColumn[]
    /** Values as text; binary as hex (`\x…`) */
    rows: (string | null)[][]
    /** Rows were left out (row limit, or the result grew past ~8 MiB) */
    truncated: boolean
    /** Some values were cut at 64 KiB and end with `…` */
    cells_truncated: boolean
    rows_affected: number | null
    elapsed_ms: number
    /** The error; next to rows / `ok`, a notice (e.g. the connection was reset) */
    message: string | null
}

export interface DbConsoleInfo {
    /** Header title: the target name or the file name */
    name: string
    engine: DbEngine
    /** Engine/version text shown next to the query editor */
    engineLabel: string
    /** Second header line */
    subtitle: string
    database: string
    schema: string | null
    /** Writes need an explicit confirmation */
    production: boolean
    /** Opened from a local copy (SQLite viewer); nothing is written back */
    local: boolean
    /** sessionStorage key for the query history */
    historyKey: string
}

/** Lets the console's AI tab ask about this database */
export interface DbAiContext {
    /** The live web-db session, or for a local SQLite file the web SSH session */
    sessionId: string
    engine: 'mysql' | 'postgres' | 'sqlite'
    serverVersion: string | null
}

/** What the user is looking at in the console, for the AI */
export interface DbAiView {
    /** `schema.table` on PostgreSQL */
    openTable: string | null
    /** One line per column: name, type, key, nullability, default */
    openTableColumns: string | null
    /** Schemas expanded in the table list, when not all of them are */
    openSchemas: string[]
}

export interface DbAdapter {
    /** Changes when the session switches to another database */
    readonly info: DbConsoleInfo
    /** Absent when the AI assistant can't be used with this database */
    readonly ai?: DbAiContext
    listTables(): Promise<DbTable[]>
    /** Databases the session can switch to; absent if it can't */
    listDatabases?(): Promise<string[]>
    switchDatabase?(database: string): Promise<void>
    schemaOverview(): Promise<DbSchemaColumn[]>
    tableStructure(
        name: string,
        schema?: string | null,
    ): Promise<DbTableStructure>
    query(sql: string, options?: { confirm?: boolean }): Promise<DbQueryResult>
    close(): Promise<void>
}

export function errorResult(message: string, elapsedMs = 0): DbQueryResult {
    return {
        kind: 'error',
        columns: [],
        rows: [],
        truncated: false,
        cells_truncated: false,
        rows_affected: null,
        elapsed_ms: elapsedMs,
        message,
    }
}

/** What a saved console session keeps: where the user was and what they typed */
export interface DbSavedState {
    sql?: string
    database?: string
    table?: { name: string; schema?: string | null } | null
    tab?: 'tables' | 'query'
    mode?: 'sql' | 'ai'
}

/** Saves the console's state to a (possibly shared) workspace session */
export interface DbConsolePersistence {
    readonly initial: DbSavedState | null
    /** Shared read-only: the saved queries are shown, but can't be changed or run */
    readonly readOnly: boolean
    save(state: DbSavedState): void
    /** Calls back with state saved by someone else; returns a function that stops it */
    watch(onRemote: (state: DbSavedState) => void): () => void
}
