// Contract shared by the web SSH files panel and the database console.
// The database console owns the implementation; the files panel only calls these.

export interface SqliteTableSummary {
    name: string
    rows: number
}

/** Lists the tables of an SQLite database file held in memory */
export async function summarizeSqlite(
    _bytes: Uint8Array,
): Promise<SqliteTableSummary[]> {
    throw new Error('SQLite viewer is not implemented yet')
}

/**
 * Opens the database console full-screen over the current page, backed by an
 * in-browser SQLite engine. Resolves when the user closes it.
 */
export async function openSqliteViewer(
    _name: string,
    _bytes: Uint8Array,
): Promise<void> {
    throw new Error('SQLite viewer is not implemented yet')
}
