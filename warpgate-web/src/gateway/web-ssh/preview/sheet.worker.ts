// Parses a spreadsheet off the main thread, so a big workbook doesn't freeze the UI
// (on a phone in particular). Cells come back as display text only.
import { read, utils, type WorkSheet } from 'xlsx'
import type { ParsedSheet, SheetRequest, SheetResponse } from './sheet'

const scope = self as unknown as {
    onmessage: ((event: MessageEvent<SheetRequest>) => void) | null
    postMessage: (message: SheetResponse) => void
}

function parseSheet(
    name: string,
    hidden: boolean,
    sheet: WorkSheet,
    maxRows: number,
    maxCols: number,
): ParsedSheet {
    const fullRef = sheet['!fullref'] ?? sheet['!ref']
    if (!fullRef) {
        return {
            name,
            hidden,
            rows: [],
            numeric: [],
            cols: 0,
            totalRows: 0,
            totalCols: 0,
        }
    }
    // labels start at A1 like in a spreadsheet app, whatever the used range is
    const full = utils.decode_range(fullRef)
    const totalRows = full.e.r + 1
    const totalCols = full.e.c + 1
    const rowCount = Math.min(totalRows, maxRows)
    const colCount = Math.min(totalCols, maxCols)
    const data = sheet['!data'] ?? []
    const rows: string[][] = []
    const numeric: (number[] | null)[] = []
    for (let r = 0; r < rowCount; r++) {
        const source = data[r]
        const row: string[] = []
        let nums: number[] | null = null
        if (source) {
            const n = Math.min(source.length, colCount)
            for (let c = 0; c < n; c++) {
                const cell = source[c]
                if (!cell || cell.t === 'z') {
                    row.push('')
                    continue
                }
                let text: string
                try {
                    text = utils.format_cell(cell)
                } catch {
                    text = String(cell.v ?? '')
                }
                row.push(text)
                if (cell.t === 'n') {
                    nums ??= []
                    nums.push(c)
                }
            }
        }
        rows.push(row)
        numeric.push(nums)
    }
    return {
        name,
        hidden,
        rows,
        numeric,
        cols: colCount,
        totalRows,
        totalCols,
    }
}

scope.onmessage = ({ data: request }) => {
    try {
        const workbook = read(request.bytes, {
            type: 'array',
            dense: true,
            sheetRows: request.maxRows,
            cellFormula: false,
            cellHTML: false,
            cellStyles: false,
        })
        const meta = workbook.Workbook?.Sheets ?? []
        const sheets = workbook.SheetNames.flatMap((name, i) => {
            const sheet = workbook.Sheets[name]
            return sheet
                ? [
                      parseSheet(
                          name,
                          Boolean(meta[i]?.Hidden),
                          sheet,
                          request.maxRows,
                          request.maxCols,
                      ),
                  ]
                : []
        })
        scope.postMessage({ ok: true, sheets })
    } catch (e) {
        scope.postMessage({
            ok: false,
            error: e instanceof Error ? e.message : String(e),
        })
    }
}
