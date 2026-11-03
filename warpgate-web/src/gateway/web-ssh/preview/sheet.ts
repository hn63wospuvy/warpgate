/** Spreadsheet parsing protocol between SheetViewer and sheet.worker */

export interface SheetRequest {
    bytes: Uint8Array
    maxRows: number
    maxCols: number
}

export interface ParsedSheet {
    name: string
    hidden: boolean
    /** Display text by row, then column; rows may be shorter than `cols` */
    rows: string[][]
    /** Per row, the columns holding numbers (right-aligned), or null */
    numeric: (number[] | null)[]
    /** Columns shown */
    cols: number
    /** Size of the sheet itself, which may exceed what's shown */
    totalRows: number
    totalCols: number
}

export type SheetResponse =
    | { ok: true; sheets: ParsedSheet[] }
    | { ok: false; error: string }

export const MAX_SHEET_ROWS = 5000
export const MAX_SHEET_COLS = 200

/** Spreadsheet column label: 0 → A, 25 → Z, 26 → AA */
export function columnName(index: number): string {
    let name = ''
    let n = index + 1
    while (n > 0) {
        const rem = (n - 1) % 26
        name = String.fromCharCode(65 + rem) + name
        n = Math.floor((n - 1) / 26)
    }
    return name
}

/** Parses a workbook in a worker; terminated if `signal` aborts */
export function parseWorkbook(
    bytes: Uint8Array,
    signal: AbortSignal,
): Promise<ParsedSheet[]> {
    return new Promise((resolve, reject) => {
        const worker = new Worker(
            new URL('./sheet.worker.ts', import.meta.url),
            {
                type: 'module',
            },
        )
        const finish = () => {
            worker.terminate()
            signal.removeEventListener('abort', onAbort)
        }
        const onAbort = () => {
            finish()
            reject(new DOMException('Aborted', 'AbortError'))
        }
        signal.addEventListener('abort', onAbort)
        worker.onmessage = (event: MessageEvent<SheetResponse>) => {
            finish()
            if (event.data.ok) {
                resolve(event.data.sheets)
            } else {
                reject(new Error(event.data.error))
            }
        }
        worker.onerror = event => {
            finish()
            reject(new Error(event.message || 'The spreadsheet reader failed'))
        }
        const request: SheetRequest = {
            bytes,
            maxRows: MAX_SHEET_ROWS,
            maxCols: MAX_SHEET_COLS,
        }
        worker.postMessage(request)
    })
}
