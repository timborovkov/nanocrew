import { pack } from '@/lib/folders';
import { columnNumber, parse, toText, workOut, Wrong } from '@/lib/formulas';
import type { Value } from '@/lib/formulas';
import { columnName, widthOf } from '@/lib/sheets';
import type { Book, Cell, Sheet } from '@/lib/sheets';

const START = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n';
const MAIN = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const RELATIONS = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships';
const PACKAGE = 'http://schemas.openxmlformats.org/package/2006';
const TYPE = 'application/vnd.openxmlformats-officedocument.spreadsheetml';
/** The first number that a format of one's own may have. */
const OWN_FORMATS = 164;

/**
 * A spreadsheet as a file for Excel and others. A formula only goes in if we can read it, so nothing in the file
 * can load or send anything there. Any other cell is text or a number, which nothing runs.
 */
export async function toXlsx(book: Book): Promise<Blob> {
    const values = workOut(book);
    const codes = book.sheets.map((sheet, index) => codesOf(sheet, values[index] ?? []));
    const formats = [...new Set(codes.flatMap((ones) => Object.values(ones)))];
    const numbers = book.sheets.map((_, index) => index + 1);
    const files = {
        '[Content_Types].xml': `<Types xmlns="${PACKAGE}/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="${TYPE}.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="${TYPE}.styles+xml"/>${numbers.map((number) => `<Override PartName="/xl/worksheets/sheet${number}.xml" ContentType="${TYPE}.worksheet+xml"/>`).join('')}</Types>`,
        '_rels/.rels': `<Relationships xmlns="${PACKAGE}/relationships"><Relationship Id="rId1" Type="${RELATIONS}/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
        // It works out everything again when it opens, in case it does something another way...
        'xl/workbook.xml': `<workbook xmlns="${MAIN}" xmlns:r="${RELATIONS}"><sheets>${book.sheets.map(({ name }, index) => `<sheet name="${escaped(name)}" sheetId="${index + 1}" r:id="rId${index + 1}"/>`).join('')}</sheets><calcPr fullCalcOnLoad="1"/></workbook>`,
        'xl/_rels/workbook.xml.rels': `<Relationships xmlns="${PACKAGE}/relationships">${numbers.map((number) => `<Relationship Id="rId${number}" Type="${RELATIONS}/worksheet" Target="worksheets/sheet${number}.xml"/>`).join('')}<Relationship Id="rId${numbers.length + 1}" Type="${RELATIONS}/styles" Target="styles.xml"/></Relationships>`,
        'xl/styles.xml': stylesOf(formats),
        ...Object.fromEntries(
            book.sheets.map((sheet, index) => [
                `xl/worksheets/sheet${index + 1}.xml`,
                sheetOf(sheet, values[index] ?? [], codes[index] ?? {}, formats),
            ]),
        ),
    };
    const packed = await pack(
        Object.entries(files).map(([path, text]) => ({
            path,
            file: new File([START + text], path),
        })),
    );

    return new Blob([packed], { type: `${TYPE}.sheet` });
}

/** The first style is plain, the second is for the names of the columns, and then there's one for each format. */
function stylesOf(formats: string[]): string {
    const codes = formats.map(
        (format, index) =>
            `<numFmt numFmtId="${OWN_FORMATS + index}" formatCode="${escaped(format)}"/>`,
    );
    const styles = formats.map(
        (_, index) =>
            `<xf numFmtId="${OWN_FORMATS + index}" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>`,
    );
    const font = '<sz val="11"/><name val="Calibri"/>';

    return `<styleSheet xmlns="${MAIN}">${codes.length > 0 ? `<numFmts count="${codes.length}">${codes.join('')}</numFmts>` : ''}<fonts count="2"><font>${font}</font><font><b/>${font}</font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="${styles.length + 2}"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/>${styles.join('')}</cellXfs></styleSheet>`;
}

/** How Excel writes the numbers in each column that has a format. */
function codesOf({ formats = {} }: Sheet, values: Value[][]): Record<string, string> {
    return Object.fromEntries(
        Object.entries(formats).map(([column, format]) => [
            column,
            codeOf(
                format,
                values.slice(1).map((row) => row[columnNumber(column)] ?? null),
            ),
        ]),
    );
}

/** Excel keeps the point of `0.##` also after a whole number, so a column has decimals or it doesn't. */
function codeOf(format: string, values: Value[]): string {
    if (format.startsWith('money ')) {
        return `#,##0.00 "${format.slice(6)}"`;
    }

    const [whole, times, end] = format === 'percent' ? ['0', 100, '%'] : ['#,##0', 1, ''];
    const isWhole = values.every(
        (value) =>
            typeof value !== 'number' || Number.isInteger(Number((value * times).toFixed(2))),
    );

    return `${whole}${isWhole ? '' : '.00'}${end}`;
}

function sheetOf(
    sheet: Sheet,
    values: Value[][],
    columns: Record<string, string>,
    formats: string[],
): string {
    const { rows } = sheet;
    const styles = Array.from({ length: widthOf(sheet) }, (_, column) => {
        const format = columns[columnName(column)];

        return format === undefined ? 0 : formats.indexOf(format) + 2;
    });
    const widths = styles.map((_, column) => {
        const longest = rows.reduce(
            (most, row) => Math.max(most, String(row[column] ?? '').length),
            8,
        );

        return `<col min="${column + 1}" max="${column + 1}" width="${Math.min(longest, 50) + 2}" customWidth="1"/>`;
    });
    const lines = rows.map((row, index) => {
        const cells = row.map((cell, column) =>
            cellOf(
                `${columnName(column)}${index + 1}`,
                cell,
                values[index]?.[column] ?? null,
                index === 0 ? 1 : (styles[column] ?? 0),
            ),
        );

        return `<row r="${index + 1}">${cells.join('')}</row>`;
    });

    return `<worksheet xmlns="${MAIN}"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews>${widths.length > 0 ? `<cols>${widths.join('')}</cols>` : ''}<sheetData>${lines.join('')}</sheetData></worksheet>`;
}

function cellOf(place: string, cell: Cell, value: Value, style: number): string {
    if (cell === null) {
        return '';
    }

    const start = `<c r="${place}" s="${style}"`;

    if (typeof cell === 'string' && cell.startsWith('=') && parse(cell.slice(1))) {
        const formula = `<f>${escaped(asWritten(cell.slice(1)))}</f>`;

        if (value instanceof Wrong) {
            return `${start}>${formula}</c>`;
        }

        const kind =
            typeof value === 'number' ? '' : typeof value === 'boolean' ? ' t="b"' : ' t="str"';

        return `${start}${kind}>${formula}<v>${escaped(typeof value === 'boolean' ? String(Number(value)) : toText(value))}</v></c>`;
    }

    if (typeof cell === 'number') {
        return `${start}><v>${cell}</v></c>`;
    }

    if (typeof cell === 'boolean') {
        return `${start} t="b"><v>${Number(cell)}</v></c>`;
    }

    // One that can't be read is text here, as it was written...
    const text = cell.startsWith("'") ? cell.slice(1) : cell;

    return `${start} t="inlineStr"><is><t xml:space="preserve">${escaped(text)}</t></is></c>`;
}

/** We also take a semicolon between the parts of a formula, but in a file it's always a comma. */
function asWritten(formula: string): string {
    return formula.replaceAll(/"(?:[^"]|"")*"|'(?:[^']|'')*'|;/g, (found) =>
        found === ';' ? ',' : found,
    );
}

/** XML has no way to write most control characters, nor half an emoji. */
function escaped(text: string): string {
    return text
        .toWellFormed()
        .replaceAll(/[^\P{Cc}\t\n\r]|[\uFFFE\uFFFF]/gu, '')
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;')
        .replaceAll('"', '&quot;');
}
