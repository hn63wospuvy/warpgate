// Contract shared by the web SSH files panel and the database console.
// The database console owns the implementation; the files panel only calls these.
// Everything heavy (sql.js, its wasm, the console UI) is imported on first use.

import { mount, unmount } from 'svelte'
import type { SqliteAdapterOptions } from './sqliteAdapter'

export interface SqliteTableSummary {
    name: string
    rows: number
}

/** Lists the tables of an SQLite database file held in memory */
export async function summarizeSqlite(
    bytes: Uint8Array,
): Promise<SqliteTableSummary[]> {
    const { openDatabase, listTables } = await import('./sqliteAdapter')
    const db = await openDatabase(bytes)
    try {
        return listTables(db)
            .filter(t => t.kind === 'table')
            .map(t => ({ name: t.name, rows: t.row_estimate ?? 0 }))
    } finally {
        db.close()
    }
}

/**
 * Opens the database console full-screen over the current page, backed by an
 * in-browser SQLite engine. Resolves when the user closes it.
 */
export async function openSqliteViewer(
    name: string,
    bytes: Uint8Array,
    options: SqliteAdapterOptions = {},
): Promise<void> {
    const [{ createSqliteAdapter }, { default: DbConsole }] = await Promise.all(
        [import('./sqliteAdapter'), import('./DbConsole.svelte')],
    )
    const adapter = await createSqliteAdapter(name, bytes, options)

    const host = document.createElement('div')
    host.className = 'wg-db-overlay'
    Object.assign(host.style, {
        position: 'fixed',
        inset: '0',
        zIndex: '1990',
    })
    document.body.appendChild(host)
    const previousOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'

    return new Promise<void>(resolve => {
        const app = mount(DbConsole, {
            target: host,
            props: {
                adapter,
                onClose: () => {
                    void unmount(app)
                    host.remove()
                    document.body.style.overflow = previousOverflow
                    resolve()
                },
            },
        })
    })
}
