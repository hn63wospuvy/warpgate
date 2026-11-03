import type { DbEngine, DbQueryResult } from './types'

/** Quotes an identifier for the engine (MySQL backticks, others double quotes) */
export function quoteIdent(engine: DbEngine, name: string): string {
    if (engine === 'MySql') {
        return `\`${name.replaceAll('`', '``')}\``
    }
    return `"${name.replaceAll('"', '""')}"`
}

export function tableRef(
    engine: DbEngine,
    name: string,
    schema?: string | null,
): string {
    const table = quoteIdent(engine, name)
    if (schema && engine !== 'Sqlite') {
        return `${quoteIdent(engine, schema)}.${table}`
    }
    return table
}

export function previewQuery(
    engine: DbEngine,
    name: string,
    schema?: string | null,
): string {
    return `SELECT * FROM ${tableRef(engine, name, schema)} LIMIT 100;`
}

export function isNumericType(type: string): boolean {
    return /int|numeric|decimal|float|real|double|serial|money/i.test(type)
}

export function formatCompact(n: number): string {
    if (n < 1000) {
        return String(n)
    }
    const units = ['k', 'M', 'B', 'T']
    let value = n
    let unit = ''
    for (const u of units) {
        if (value < 1000) {
            break
        }
        value /= 1000
        unit = u
    }
    return `${value < 10 ? value.toFixed(1).replace(/\.0$/, '') : Math.round(value)}${unit}`
}

export function resultToTsv(result: DbQueryResult): string {
    const clean = (v: string | null) => (v ?? '').replace(/[\t\r\n]+/g, ' ')
    return [result.columns.map(c => c.name), ...result.rows]
        .map(row => row.map(clean).join('\t'))
        .join('\n')
}

export function resultToCsv(result: DbQueryResult): string {
    const esc = (v: string | null) => {
        if (v === null) {
            return ''
        }
        return /[",\r\n]/.test(v) ? `"${v.replaceAll('"', '""')}"` : v
    }
    return [result.columns.map(c => c.name), ...result.rows]
        .map(row => row.map(esc).join(','))
        .join('\r\n')
}

const HISTORY_LIMIT = 25

export function loadHistory(key: string): string[] {
    try {
        const parsed = JSON.parse(sessionStorage.getItem(key) ?? '[]')
        return Array.isArray(parsed)
            ? parsed.filter((x): x is string => typeof x === 'string')
            : []
    } catch {
        return []
    }
}

export function pushHistory(key: string, sql: string): string[] {
    const next = [sql, ...loadHistory(key).filter(x => x !== sql)].slice(
        0,
        HISTORY_LIMIT,
    )
    try {
        sessionStorage.setItem(key, JSON.stringify(next))
    } catch {
        // storage full or unavailable
    }
    return next
}
