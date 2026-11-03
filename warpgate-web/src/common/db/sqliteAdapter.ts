// In-browser SQLite engine for database files opened from the SFTP panel.
// Loaded lazily (sql.js + its wasm are only fetched when a file is opened).

import initSqlJs from 'sql.js'
import wasmUrl from 'sql.js/dist/sql-wasm-browser.wasm?url'
import { quoteIdent } from './sql'
import {
    type DbAdapter,
    type DbColumn,
    type DbQueryResult,
    type DbSchemaColumn,
    type DbTable,
    errorResult,
} from './types'

type SqlJs = initSqlJs.SqlJsStatic
type Database = initSqlJs.Database
type SqlValue = initSqlJs.SqlValue

const MAX_ROWS = 500
const MAX_BLOB_PREVIEW = 256

let sqlJs: Promise<SqlJs> | null = null

function loadSqlJs(): Promise<SqlJs> {
    sqlJs ??= initSqlJs({ locateFile: () => wasmUrl }).catch(e => {
        sqlJs = null
        throw e
    })
    return sqlJs
}

export async function openDatabase(bytes: Uint8Array): Promise<Database> {
    const SQL = await loadSqlJs()
    const db = new SQL.Database(bytes)
    try {
        // sql.js only notices a non-database file on first access
        db.exec('SELECT count(*) FROM sqlite_master')
    } catch (e) {
        db.close()
        throw new Error(
            `This file can't be opened as an SQLite database: ${e instanceof Error ? e.message : String(e)}`,
        )
    }
    return db
}

function scalar(db: Database, sql: string): SqlValue {
    return db.exec(sql)[0]?.values[0]?.[0] ?? null
}

function toHex(bytes: Uint8Array): string {
    let out = '\\x'
    const n = Math.min(bytes.length, MAX_BLOB_PREVIEW)
    for (let i = 0; i < n; i++) {
        out += (bytes[i] ?? 0).toString(16).padStart(2, '0')
    }
    return bytes.length > n ? `${out}…` : out
}

function render(v: SqlValue): string | null {
    if (v === null || v === undefined) {
        return null
    }
    if (v instanceof Uint8Array) {
        return toHex(v)
    }
    return String(v)
}

function valueType(v: SqlValue): string {
    if (typeof v === 'number') {
        return Number.isInteger(v) ? 'integer' : 'real'
    }
    if (typeof v === 'bigint') {
        return 'integer'
    }
    if (v instanceof Uint8Array) {
        return 'blob'
    }
    return 'text'
}

export function listTables(db: Database): DbTable[] {
    const res = db.exec(
        "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    return (res[0]?.values ?? []).map(([name, type]) => {
        const tableName = String(name)
        let rows: number | null = null
        if (type === 'table') {
            try {
                rows = Number(
                    scalar(
                        db,
                        `SELECT count(*) FROM ${quoteIdent('Sqlite', tableName)}`,
                    ),
                )
            } catch {
                rows = null
            }
        }
        return {
            name: tableName,
            schema: null,
            kind: type === 'view' ? 'view' : 'table',
            row_estimate: rows,
        }
    })
}

function tableColumns(db: Database, name: string): DbColumn[] {
    const q = quoteIdent('Sqlite', name)
    const info = db.exec(`PRAGMA table_info(${q})`)[0]?.values ?? []
    const fks = new Set(
        (db.exec(`PRAGMA foreign_key_list(${q})`)[0]?.values ?? []).map(r =>
            String(r[3]),
        ),
    )
    const unique = new Set<string>()
    for (const idx of db.exec(`PRAGMA index_list(${q})`)[0]?.values ?? []) {
        // seq, name, unique, origin, partial
        if (idx[2] !== 1) {
            continue
        }
        const cols =
            db.exec(
                `PRAGMA index_info(${quoteIdent('Sqlite', String(idx[1]))})`,
            )[0]?.values ?? []
        if (cols.length === 1) {
            unique.add(String(cols[0]?.[2]))
        }
    }
    // cid, name, type, notnull, dflt_value, pk
    return info.map(([, colName, type, notnull, dflt, pk]) => {
        const n = String(colName)
        return {
            name: n,
            data_type: String(type ?? '') || 'any',
            nullable: notnull !== 1 && !(Number(pk) > 0),
            key:
                Number(pk) > 0
                    ? 'PK'
                    : fks.has(n)
                      ? 'FK'
                      : unique.has(n)
                        ? 'UNI'
                        : null,
            default: dflt === null || dflt === undefined ? null : String(dflt),
        }
    })
}

function runQuery(db: Database, sql: string): DbQueryResult {
    const started = performance.now()
    const elapsed = () => Math.round(performance.now() - started)
    const changesBefore = Number(scalar(db, 'SELECT total_changes()'))
    let rowsResult: DbQueryResult | null = null
    let statements = 0
    try {
        for (const stmt of db.iterateStatements(sql)) {
            statements++
            try {
                const names = stmt.getColumnNames()
                if (names.length === 0) {
                    stmt.run()
                    continue
                }
                const rows: (string | null)[][] = []
                const types: string[] = names.map(() => '')
                let truncated = false
                while (stmt.step()) {
                    if (rows.length >= MAX_ROWS) {
                        truncated = true
                        break
                    }
                    const values = stmt.get()
                    values.forEach((v, i) => {
                        if (!types[i] && v !== null) {
                            types[i] = valueType(v)
                        }
                    })
                    rows.push(values.map(render))
                }
                rowsResult = {
                    kind: 'rows',
                    columns: names.map((name, i) => ({
                        name,
                        data_type: types[i] ?? '',
                    })),
                    rows,
                    truncated,
                    cells_truncated: false,
                    rows_affected: null,
                    elapsed_ms: 0,
                    message: null,
                }
            } finally {
                stmt.free()
            }
        }
    } catch (e) {
        return errorResult(
            e instanceof Error ? e.message : String(e),
            elapsed(),
        )
    }
    if (rowsResult) {
        return { ...rowsResult, elapsed_ms: elapsed() }
    }
    if (statements === 0) {
        return errorResult('Nothing to run.', elapsed())
    }
    const affected =
        Number(scalar(db, 'SELECT total_changes()')) - changesBefore
    return {
        kind: 'ok',
        columns: [],
        rows: [],
        truncated: false,
        cells_truncated: false,
        rows_affected: affected,
        elapsed_ms: elapsed(),
        message: null,
    }
}

function schemaOverview(db: Database): DbSchemaColumn[] {
    const out: DbSchemaColumn[] = []
    const tables =
        db.exec(
            "SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )[0]?.values ?? []
    for (const [name] of tables) {
        const table = String(name)
        const q = quoteIdent('Sqlite', table)
        // cid, name, type, …
        for (const [, column, type] of db.exec(`PRAGMA table_info(${q})`)[0]
            ?.values ?? []) {
            out.push({
                schema: null,
                table,
                column: String(column),
                data_type: String(type ?? '') || 'any',
            })
        }
    }
    return out
}

export interface SqliteAdapterOptions {
    /** The web SSH session the file came from, for the AI query assistant */
    aiSessionId?: string
}

export async function createSqliteAdapter(
    name: string,
    bytes: Uint8Array,
    options: SqliteAdapterOptions = {},
): Promise<DbAdapter> {
    const db = await openDatabase(bytes)
    const version = String(scalar(db, 'SELECT sqlite_version()') ?? '')
    let open = true
    const ensureOpen = () => {
        if (!open) {
            throw new Error('The database was closed.')
        }
    }
    return {
        info: {
            name,
            engine: 'Sqlite',
            engineLabel: version ? `SQLite ${version}` : 'SQLite',
            subtitle: `Changes aren't saved to the server · ${version ? `SQLite ${version}` : 'SQLite'}`,
            database: 'main',
            schema: null,
            production: false,
            local: true,
            historyKey: `warpgate:dbHistory:sqlite:${name}`,
        },
        ai: options.aiSessionId
            ? {
                  sessionId: options.aiSessionId,
                  engine: 'sqlite',
                  serverVersion: version || null,
              }
            : undefined,
        async listTables() {
            ensureOpen()
            return listTables(db)
        },
        async tableStructure(table) {
            ensureOpen()
            return {
                name: table,
                schema: null,
                columns: tableColumns(db, table),
            }
        },
        async schemaOverview() {
            ensureOpen()
            return schemaOverview(db)
        },
        async query(sql) {
            ensureOpen()
            return runQuery(db, sql)
        },
        async close() {
            if (open) {
                open = false
                db.close()
            }
        },
    }
}
