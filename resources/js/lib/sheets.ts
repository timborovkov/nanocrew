import { toText, workOut, Wrong } from '@/lib/formulas';
import type { Value } from '@/lib/formulas';
import { reveal } from '@/lib/reveal';

/** A formula, if it's text that starts with `=`. An apostrophe in front says that it's only text. */
export type Cell = string | number | boolean | null;

export interface Sheet {
    name: string;
    /** How the numbers in a column look, by its letters. */
    formats?: Record<string, string>;
    /** The first one has the names of the columns. */
    rows: Cell[][];
}

/** What a spreadsheet is made of. `actions::sheets` checks it before it's saved. */
export interface Book {
    sheets: Sheet[];
}

/** All of them count from 0. */
export interface Place {
    sheet: number;
    row: number;
    column: number;
}

/** Where changes are saved, and the version that's on screen. */
export interface Editing {
    page: number;
    revision: number;
    /** Where to save them, if it's not where people of the space do. */
    address?: string;
}

/** What someone changed and hasn't saved, and the version it began with. */
export interface Draft {
    revision: number;
    book: Book;
}

/** By artifact, so closing one or looking at another chat loses nothing. */
export const DRAFTS = new Map<number, Draft>();

export const MAX_ROWS = 5000;
export const MAX_COLUMNS = 100;

export function readBook(source: string): Book {
    try {
        const book = JSON.parse(source) as Partial<Book> | null;

        return { sheets: Array.isArray(book?.sheets) ? book.sheets : [] };
    } catch {
        return { sheets: [] };
    }
}

/** Counts from 0: 0 is `A` and 26 is `AA`. */
export function columnName(column: number): string {
    const last = String.fromCharCode(65 + (column % 26));

    return column < 26 ? last : columnName(Math.floor(column / 26) - 1) + last;
}

export function widthOf({ rows }: Sheet): number {
    return rows.reduce((most, { length }) => Math.max(most, length), 0);
}

/** What someone types to get this cell. */
export function typedAs(cell: Cell): string {
    return typeof cell === 'boolean' ? String(cell).toUpperCase() : String(cell ?? '');
}

/** What someone typed, as a cell. */
export function cellOf(typed: string): Cell {
    const text = typed.trim();

    if (text === '') {
        return null;
    }

    if (/^(true|false)$/i.test(text)) {
        return text.toLowerCase() === 'true';
    }

    // Not 007, nor more digits than a number here can hold...
    const [, number, percent] = /^(-?(?:0|[1-9]\d{0,14})(?:\.\d{1,12})?)(%?)$/.exec(text) ?? [];

    if (number !== undefined) {
        return percent ? Number((Number(number) / 100).toPrecision(15)) : Number(number);
    }

    return text.startsWith('=') ? text : typed;
}

/** The same spreadsheet with another cell in it. What's empty at the end of a row or a sheet goes. */
export function withCell(book: Book, { sheet, row, column }: Place, cell: Cell): Book {
    return {
        sheets: book.sheets.map((one, index) => {
            if (index !== sheet) {
                return one;
            }

            const rows = [...one.rows];

            while (rows.length <= row) {
                rows.push([]);
            }

            const cells = [...(rows[row] ?? [])];

            while (cells.length <= column) {
                cells.push(null);
            }

            cells[column] = cell;
            rows[row] = cells;

            return { ...one, rows: trimmed(rows) };
        }),
    };
}

/** The same spreadsheet with what was copied from another one, from this cell on. */
export function withPasted(book: Book, at: Place, text: string): Book {
    const pasted = pastedRows(text).slice(0, MAX_ROWS - at.row);
    const sheet = book.sheets[at.sheet];

    if (!sheet) {
        return book;
    }

    const rows = [...sheet.rows];

    for (const [index, typed] of pasted.entries()) {
        const row = at.row + index;

        while (rows.length <= row) {
            rows.push([]);
        }

        const cells = [...(rows[row] ?? [])];

        for (const [column, one] of typed.slice(0, MAX_COLUMNS - at.column).entries()) {
            while (cells.length < at.column + column) {
                cells.push(null);
            }

            cells[at.column + column] = cellOf(one);
        }

        rows[row] = cells;
    }

    return {
        sheets: book.sheets.map((one, index) =>
            index === at.sheet ? { ...one, rows: trimmed(rows) } : one,
        ),
    };
}

/** What's empty at the end of a row or a sheet goes. */
function trimmed(rows: Cell[][]): Cell[][] {
    const short = rows.map((cells) =>
        cells.at(-1) === null
            ? cells.slice(0, cells.findLastIndex((value) => value !== null) + 1)
            : cells,
    );

    return short.slice(0, short.findLastIndex(({ length }) => length > 0) + 1);
}

/** Tabs between cells and a line for each row. A cell with a line break in it is in quotes. */
function pastedRows(text: string): string[][] {
    const rows: string[][] = [];
    const cell = /(?:"((?:[^"]|"")*)"(?=[\t\r\n]|$)|([^\t\r\n]*))(\t|\r\n|\r|\n|$)/y;
    let row: string[] = [];

    while (cell.lastIndex < text.length) {
        const [, quoted, plain = '', end] = cell.exec(text) ?? [];
        row.push(quoted?.replaceAll('""', '"') ?? plain);

        if (end === '\t') {
            // Nothing after the last tab is an empty cell too...
            if (cell.lastIndex === text.length) {
                row.push('');
            }

            continue;
        }

        rows.push(row);
        row = [];
    }

    return row.length > 0 ? [...rows, row] : rows;
}

/** What's left to save once a draft was: what they changed while that took, on top of the new version. */
export function draftAfter(sent: Draft, now: Draft | undefined): Draft | undefined {
    return now && now.book !== sent.book
        ? { revision: sent.revision + 1, book: now.book }
        : undefined;
}

/** What a cell shows, given what it comes to and how its column looks. */
export function shownCell(value: Value, format?: string): string {
    if (typeof value !== 'number') {
        return reveal(toText(value));
    }

    if (format === 'percent') {
        return value.toLocaleString([], { style: 'percent', maximumFractionDigits: 2 });
    }

    if (format === 'number') {
        return value.toLocaleString([], { maximumFractionDigits: 2 });
    }

    return format?.startsWith('money ')
        ? value.toLocaleString([], { style: 'currency', currency: format.slice(6) })
        : toText(value);
}

/** The address in a cell, if that's all there is in it. */
export function linkIn(value: Value): string | undefined {
    const isAddress =
        typeof value === 'string' && /^https?:\/\/\S+$/i.test(value) && URL.canParse(value);

    return isAddress ? new URL(value).href : undefined;
}

/** What another spreadsheet would run, if it's pasted there. `services::csv` knows the same ones. */
const RUNS = /^[=+\-@＝＋－＠]/u;

/** A sheet as it's pasted into another spreadsheet: what its cells come to, and nothing that runs. */
export function asPasted(values: Value[][]): string {
    return values
        .map((row) =>
            row
                .map((value) => {
                    const text = toText(value).replaceAll(/[\t\r\n]+/g, ' ');

                    return typeof value === 'string' && RUNS.test(text.trimStart())
                        ? `'${text}`
                        : text;
                })
                .join('\t'),
        )
        .join('\n');
}

/** All of a spreadsheet as it's pasted. With several sheets, each has its name above it. */
export function asText(book: Book): string {
    const values = workOut(book);

    return book.sheets
        .map(({ name }, index) => {
            const text = asPasted(values[index] ?? []);

            return book.sheets.length > 1 ? `${asPasted([[name]])}\n${text}` : text;
        })
        .join('\n\n');
}

export function isWrong(value: Value): boolean {
    return value instanceof Wrong;
}

/** Go to a cell that `SheetRow` drew, and say whether it was there. */
export function focusCell(table: HTMLTableElement | null, row: number, column: number): boolean {
    const cell = table?.querySelector<HTMLElement>(`[data-at="${row}:${column}"]`);
    cell?.focus();

    return Boolean(cell);
}
