/**
 * Works out the formulas in a spreadsheet. A stranger may have written them, so there's nothing here that loads or
 * sends anything, and a limit on all that could freeze the page.
 */

import type { Book, Cell } from '@/lib/sheets';

/** What went wrong in a formula, named as other spreadsheets do. */
export class Wrong {
    readonly code: string;

    constructor(
        code: '#ERROR!' | '#VALUE!' | '#REF!' | '#DIV/0!' | '#LOOP!' | '#LIMIT!' | '#NUM!',
    ) {
        this.code = code;
    }
}

export type Value = string | number | boolean | null | Wrong;

const BROKEN = new Wrong('#ERROR!');
const NO_VALUE = new Wrong('#VALUE!');
const NO_PLACE = new Wrong('#REF!');
const NO_NUMBER = new Wrong('#NUM!');
const TOO_MUCH = new Wrong('#LIMIT!');

/** How many cells the formulas of one spreadsheet may read together from areas. */
const MAX_READ = 2_000_000;
const MAX_TEXT = 5_000;
/** How far brackets go into each other, and how long a line of cells that need each other is, in one go. */
const MAX_NESTED = 40;
const MAX_DEPTH = 400;

interface Area {
    sheet: string | undefined;
    from: { row: number; column: number };
    to: { row: number; column: number };
}

type Part =
    | { kind: 'value'; value: string | number | boolean }
    | { kind: 'area'; area: Area; isOne: boolean }
    | { kind: 'call'; name: string; parts: Part[] }
    | { kind: 'sign'; part: Part; sign: '-' | '+' | '%' }
    | { kind: 'both'; mark: string; left: Part; right: Part };

const TOKEN =
    /\s*(?:("(?:[^"]|"")*")|((?:'(?:[^']|'')+'|[\p{L}_][\p{L}\p{N}_.]*)!)?(\$?[A-Za-z]{1,3}\$?\d{1,7}(?::\$?[A-Za-z]{1,3}\$?\d{1,7})?|\$?[A-Za-z]{1,3}:\$?[A-Za-z]{1,3})(?![\p{L}\p{N}_(])|(\d+\.?\d*(?:[eE][+-]?\d+)?|\.\d+(?:[eE][+-]?\d+)?)|([A-Za-z][A-Za-z0-9.]*)|(<=|>=|<>|[-+*/^&=<>(),;%]))/uy;

type Token =
    | { kind: 'text' | 'word' | 'mark'; text: string }
    | { kind: 'number'; number: number }
    | { kind: 'area'; area: Area; isOne: boolean };

const ORDER = [['=', '<>', '<', '>', '<=', '>='], ['&'], ['+', '-'], ['*', '/'], ['^']];

class Unreadable extends Error {}

/** Read a formula without its `=`. Nothing, if it makes no sense. */
export function parse(formula: string): Part | undefined {
    const tokens = split(formula);

    if (!tokens) {
        return undefined;
    }

    let at = 0;
    let nested = 0;
    const next = (...marks: string[]) => {
        const token = tokens[at];
        const isNext = token?.kind === 'mark' && marks.includes(token.text);

        if (isNext) {
            at++;
        }

        return isNext ? token.text : undefined;
    };
    const expect = (mark: string) => {
        if (!next(mark)) {
            throw new Unreadable();
        }
    };

    function both(level: number): Part {
        const marks = ORDER[level];

        if (!marks) {
            return signed();
        }

        let left = both(level + 1);

        for (let mark = next(...marks); mark; mark = next(...marks)) {
            left = { kind: 'both', mark, left, right: both(level + 1) };
        }

        return left;
    }

    function signed(): Part {
        const sign = next('-', '+') as '-' | '+' | undefined;

        if (sign) {
            return deeper(() => ({ kind: 'sign', sign, part: signed() }));
        }

        let part = single();

        while (next('%')) {
            part = { kind: 'sign', sign: '%', part };
        }

        return part;
    }

    function single(): Part {
        const token = tokens?.[at++];

        switch (token?.kind) {
            case 'text':
                return { kind: 'value', value: token.text };
            case 'number':
                return { kind: 'value', value: token.number };
            case 'area':
                return token;
            case 'word':
                return word(token.text.toUpperCase());
            case 'mark':
                if (token.text === '(') {
                    const part = deeper(() => both(0));
                    expect(')');

                    return part;
                }
        }

        throw new Unreadable();
    }

    function word(name: string): Part {
        if (!next('(')) {
            if (name === 'TRUE' || name === 'FALSE') {
                return { kind: 'value', value: name === 'TRUE' };
            }

            throw new Unreadable();
        }

        const parts: Part[] = [];

        if (!next(')')) {
            deeper(() => {
                do {
                    parts.push(both(0));
                } while (next(',', ';'));
            });
            expect(')');
        }

        if (!FUNCTIONS.has(name)) {
            throw new Unreadable();
        }

        return { kind: 'call', name, parts };
    }

    function deeper<T>(read: () => T): T {
        if (++nested > MAX_NESTED) {
            throw new Unreadable();
        }

        const result = read();
        nested--;

        return result;
    }

    try {
        const part = both(0);

        return at === tokens.length ? part : undefined;
    } catch (error) {
        if (error instanceof Unreadable) {
            return undefined;
        }

        throw error;
    }
}

function split(formula: string): Token[] | undefined {
    const tokens: Token[] = [];
    const text = formula.trimEnd();
    let at = 0;

    while (at < text.length) {
        TOKEN.lastIndex = at;
        const found = TOKEN.exec(text);

        if (!found) {
            return undefined;
        }

        const [, quoted, sheet, place, number, word, mark] = found;
        at = TOKEN.lastIndex;

        if (quoted !== undefined) {
            tokens.push({ kind: 'text', text: quoted.slice(1, -1).replaceAll('""', '"') });
        } else if (place !== undefined) {
            tokens.push({ kind: 'area', area: areaOf(place, sheet), isOne: !place.includes(':') });
        } else if (number !== undefined) {
            tokens.push({ kind: 'number', number: Number(number) });
        } else {
            tokens.push(
                word === undefined
                    ? { kind: 'mark', text: mark ?? '' }
                    : { kind: 'word', text: word },
            );
        }
    }

    return tokens;
}

function areaOf(place: string, sheet: string | undefined): Area {
    const [start = '', end = start] = place.replaceAll('$', '').toUpperCase().split(':');
    const [first, last] = [placeOf(start), placeOf(end)];
    const name = sheet?.slice(0, -1);

    return {
        sheet: name?.startsWith("'") ? name.slice(1, -1).replaceAll("''", "'") : name,
        from: {
            row: Math.min(first.row ?? 0, last.row ?? 0),
            column: Math.min(first.column, last.column),
        },
        to: {
            // A whole column goes as far as there are rows...
            row: Math.max(first.row ?? Infinity, last.row ?? Infinity),
            column: Math.max(first.column, last.column),
        },
    };
}

function placeOf(name: string): { row: number | undefined; column: number } {
    const letters = /^[A-Z]+/.exec(name)?.[0] ?? '';
    const digits = name.slice(letters.length);

    return { row: digits ? Number(digits) - 1 : undefined, column: columnNumber(letters) };
}

/** Counts from 0: `A` is 0 and `AA` is 26. */
export function columnNumber(letters: string): number {
    return [...letters].reduce((number, letter) => number * 26 + letter.charCodeAt(0) - 64, 0) - 1;
}

interface Place {
    sheet: number;
    row: number;
    column: number;
}

/** A line of cells that need each other is too long to follow in one go. It says where to go on. */
class TooDeep extends Error {
    readonly at: Place;

    constructor(at: Place) {
        super();
        this.at = at;
    }
}

/** What every cell comes to: by sheet, then row, then column. */
export function workOut(book: Book): Value[][][] {
    return new Worker(book).all();
}

/** What a part of a formula is on its way: one value, or all of an area. */
type Taken = Value | Value[][];

class Worker {
    private readonly book: Book;
    private readonly numbers: Map<string, number>;
    private readonly known = new Map<string, Value>();
    private readonly parts = new Map<string, Part>();
    private readonly open = new Set<string>();
    private left = MAX_READ;

    constructor(book: Book) {
        this.book = book;
        this.numbers = new Map(book.sheets.map(({ name }, index) => [name.toLowerCase(), index]));
    }

    all(): Value[][][] {
        for (const [sheet, { rows }] of this.book.sheets.entries()) {
            for (const [row, cells] of rows.entries()) {
                for (const [column, cell] of cells.entries()) {
                    if (isFormula(cell)) {
                        this.follow({ sheet, row, column });
                    }
                }
            }
        }

        return this.book.sheets.map(({ rows }, sheet) =>
            rows.map((cells, row) =>
                cells.map((cell, column) =>
                    isFormula(cell)
                        ? (this.known.get(keyOf({ sheet, row, column })) ?? TOO_MUCH)
                        : plain(cell),
                ),
            ),
        );
    }

    /** Work out a cell, and before it whatever it needs that's too far away. */
    private follow(first: Place): void {
        const waiting = [first];
        const seen = new Set([keyOf(first)]);

        for (let place = waiting.at(-1); place; place = waiting.at(-1)) {
            this.open.clear();

            try {
                this.cell(place.sheet, place.row, place.column);
                waiting.pop();
            } catch (error) {
                if (error instanceof TooDeep) {
                    const key = keyOf(error.at);

                    // It waits for itself...
                    if (seen.has(key)) {
                        this.known.set(key, new Wrong('#LOOP!'));
                    } else {
                        seen.add(key);
                        waiting.push(error.at);
                    }
                } else if (error instanceof RangeError) {
                    // A formula that's one long line can use up the browser's own room for this...
                    this.known.set(keyOf(place), TOO_MUCH);
                } else {
                    throw error;
                }
            }
        }
    }

    private cell(sheet: number, row: number, column: number): Value {
        const cell = this.book.sheets[sheet]?.rows[row]?.[column] ?? null;

        if (!isFormula(cell)) {
            return plain(cell);
        }

        const key = keyOf({ sheet, row, column });
        const known = this.known.get(key);

        if (known !== undefined) {
            return known;
        }

        if (this.open.has(key)) {
            return new Wrong('#LOOP!');
        }

        if (this.open.size >= MAX_DEPTH) {
            throw new TooDeep({ sheet, row, column });
        }

        this.open.add(key);
        const part = this.parts.get(cell) ?? parse(cell.slice(1));

        if (part) {
            this.parts.set(cell, part);
        }

        const value = part ? whole(this.one(part, sheet)) : BROKEN;
        this.open.delete(key);
        this.known.set(key, value);

        return value;
    }

    private one(part: Part, sheet: number): Value {
        const taken = this.take(part, sheet);

        return Array.isArray(taken) ? NO_VALUE : taken;
    }

    private take(part: Part, sheet: number): Taken {
        switch (part.kind) {
            case 'value':
                return part.value;
            case 'area':
                return this.area(part.area, part.isOne, sheet);
            case 'sign': {
                const number = toNumber(this.one(part.part, sheet));

                if (number instanceof Wrong) {
                    return number;
                }

                return part.sign === '%' ? number / 100 : part.sign === '-' ? -number : number;
            }
            case 'both':
                return combine(part.mark, this.one(part.left, sheet), this.one(part.right, sheet));
            case 'call':
                return this.call(part.name, part.parts, sheet);
        }
    }

    private area({ sheet: name, from, to }: Area, isOne: boolean, here: number): Taken {
        const sheet = name === undefined ? here : this.numbers.get(name.toLowerCase());
        const rows = sheet === undefined ? undefined : this.book.sheets[sheet]?.rows;

        if (sheet === undefined || !rows || from.row < 0) {
            return NO_PLACE;
        }

        if (isOne) {
            return this.cell(sheet, from.row, from.column);
        }

        const values: Value[][] = [];

        for (let row = from.row; row <= Math.min(to.row, rows.length - 1); row++) {
            const line: Value[] = [];

            for (let column = from.column; column <= Math.min(to.column, 99); column++) {
                if (this.left-- <= 0) {
                    return TOO_MUCH;
                }

                line.push(this.cell(sheet, row, column));
            }

            values.push(line);
        }

        return values;
    }

    private call(name: string, parts: Part[], sheet: number): Value {
        const [first, second, third] = parts;

        // Only what's needed is worked out, so the other half may be wrong...
        if (name === 'IF') {
            const holds = first ? toFlag(this.one(first, sheet)) : BROKEN;

            if (holds instanceof Wrong || !second || parts.length > 3) {
                return holds instanceof Wrong ? holds : BROKEN;
            }

            return holds ? this.one(second, sheet) : third ? this.one(third, sheet) : false;
        }

        if (name === 'IFERROR') {
            const value = first && parts.length === 2 ? this.one(first, sheet) : BROKEN;

            return value instanceof Wrong && second ? this.one(second, sheet) : value;
        }

        const [least, most, run] = FUNCTIONS.get(name) ?? [1, 0, () => BROKEN];

        if (parts.length < least || parts.length > most) {
            return BROKEN;
        }

        return run(
            parts.map((part) => {
                const taken = this.take(part, sheet);

                // Text in a cell doesn't count in a sum, but text in the formula itself does...
                return part.kind === 'area' && !Array.isArray(taken) ? [[taken]] : taken;
            }),
        );
    }
}

function keyOf({ sheet, row, column }: Place): string {
    return `${sheet} ${row} ${column}`;
}

function isFormula(cell: Cell): cell is string {
    return typeof cell === 'string' && cell.startsWith('=');
}

/** An apostrophe in front only says that it's text. */
function plain(cell: Cell): Exclude<Value, Wrong> {
    return typeof cell === 'string' && cell.startsWith("'") ? cell.slice(1) : cell;
}

/** What a cell shows of what its formula came to. An empty cell counts as 0. */
function whole(value: Value): Value {
    if (typeof value === 'number' && !Number.isFinite(value)) {
        return NO_NUMBER;
    }

    if (typeof value === 'string' && value.length > MAX_TEXT) {
        return TOO_MUCH;
    }

    return value ?? 0;
}

function toNumber(value: Value): number | Wrong {
    if (typeof value === 'string') {
        // JavaScript takes 0x10 for 16, and no spreadsheet does...
        const number = /^\s*[-+]?[\d.]+(e[-+]?\d+)?\s*$/i.test(value) ? Number(value) : NaN;

        return Number.isFinite(number) ? number : NO_VALUE;
    }

    return value instanceof Wrong ? value : Number(value);
}

function toFlag(value: Value): boolean | Wrong {
    if (typeof value === 'string') {
        const word = value.toUpperCase();

        return word === 'TRUE' ? true : word === 'FALSE' ? false : NO_VALUE;
    }

    return value instanceof Wrong ? value : Boolean(value);
}

export function toText(value: Value): string {
    if (value instanceof Wrong) {
        return value.code;
    }

    if (typeof value === 'number') {
        // Without what's left over from counting in binary...
        return String(Number(value.toPrecision(15)));
    }

    return typeof value === 'boolean' ? String(value).toUpperCase() : (value ?? '');
}

function combine(mark: string, left: Value, right: Value): Value {
    if (left instanceof Wrong || right instanceof Wrong) {
        return left instanceof Wrong ? left : right;
    }

    if (mark === '&') {
        return whole(toText(left) + toText(right));
    }

    if (ORDER[0]?.includes(mark)) {
        return holds(mark, compare(left, right));
    }

    const [a, b] = [toNumber(left), toNumber(right)];

    if (a instanceof Wrong || b instanceof Wrong) {
        return a instanceof Wrong ? a : b;
    }

    switch (mark) {
        case '+':
            return whole(a + b);
        case '-':
            return whole(a - b);
        case '*':
            return whole(a * b);
        case '/':
            return b === 0 ? new Wrong('#DIV/0!') : whole(a / b);
        default:
            return whole(a ** b);
    }
}

function holds(mark: string, order: number): boolean {
    switch (mark) {
        case '=':
            return order === 0;
        case '<>':
            return order !== 0;
        case '<':
            return order < 0;
        case '>':
            return order > 0;
        case '<=':
            return order <= 0;
        default:
            return order >= 0;
    }
}

type Good = Exclude<Value, Wrong>;

/** Numbers come before texts, and texts before true and false. An empty cell is like either. */
function compare(left: Good, right: Good): number {
    const a = left ?? emptyLike(right);
    const b = right ?? emptyLike(left);
    const rank = (value: Good) =>
        typeof value === 'number' ? 0 : typeof value === 'string' ? 1 : 2;

    if (rank(a) !== rank(b)) {
        return rank(a) - rank(b);
    }

    if (typeof a === 'string' && typeof b === 'string') {
        const [one, other] = [a.toLowerCase(), b.toLowerCase()];

        return one < other ? -1 : one > other ? 1 : 0;
    }

    // Without what's left over from counting in binary, or 0.1+0.2 isn't 0.3...
    return Number(Number(a).toPrecision(15)) - Number(Number(b).toPrecision(15));
}

function emptyLike(value: Good): Good {
    return typeof value === 'string' ? '' : typeof value === 'boolean' ? false : 0;
}

/** A single value, also if it's an area of one cell. */
function single(taken: Taken): Value {
    if (!Array.isArray(taken)) {
        return taken;
    }

    return taken.length === 1 && taken[0]?.length === 1 ? (taken[0][0] ?? null) : NO_VALUE;
}

/** The numbers in some areas and values. Text in an area doesn't count, as in other spreadsheets. */
function numbersIn(taken: Taken[]): number[] | Wrong {
    const numbers: number[] = [];

    for (const one of taken) {
        for (const value of Array.isArray(one) ? one.flat() : [one]) {
            if (value instanceof Wrong) {
                return value;
            }

            if (typeof value === 'number') {
                numbers.push(value);
            } else if (!Array.isArray(one) && value !== null) {
                const number = toNumber(value);

                if (number instanceof Wrong) {
                    return number;
                }

                numbers.push(number);
            }
        }
    }

    return numbers;
}

const total = (numbers: number[]) => numbers.reduce((sum, number) => sum + number, 0);

type Run = (taken: Taken[]) => Value;

const ofNumbers =
    (run: (numbers: number[]) => Value): Run =>
    (taken) => {
        const numbers = numbersIn(taken);

        return numbers instanceof Wrong ? numbers : run(numbers);
    };

/** One that takes a few single numbers. */
const ofEach =
    (run: (...numbers: number[]) => Value): Run =>
    (taken) => {
        const numbers: number[] = [];

        for (const one of taken) {
            const number = toNumber(single(one));

            if (number instanceof Wrong) {
                return number;
            }

            numbers.push(number);
        }

        return run(...numbers);
    };

const ofText =
    (run: (text: string) => Value): Run =>
    ([one = null]) => {
        const value = single(one);

        return value instanceof Wrong ? value : run(toText(value));
    };

const ofFlags =
    (run: (flags: boolean[]) => boolean): Run =>
    (taken) => {
        const flags: boolean[] = [];

        for (const one of taken) {
            for (const value of Array.isArray(one) ? one.flat() : [one]) {
                // Neither text nor empty cells in an area count...
                if (Array.isArray(one) && (value === null || typeof value === 'string')) {
                    continue;
                }

                const flag = toFlag(value);

                if (flag instanceof Wrong) {
                    return flag;
                }

                flags.push(flag);
            }
        }

        return flags.length > 0 ? run(flags) : NO_VALUE;
    };

/** The rows or cells of one area where another one fits, for SUMIF and those like it. */
const where =
    (run: (numbers: number[], count: number) => Value): Run =>
    ([area = null, condition = null, summed = area]) => {
        const wanted = single(condition);

        if (!Array.isArray(area) || !Array.isArray(summed)) {
            return area instanceof Wrong ? area : NO_VALUE;
        }

        if (wanted instanceof Wrong) {
            return wanted;
        }

        const fits = fitting(wanted);
        const numbers: number[] = [];
        let count = 0;

        for (const [row, line] of area.entries()) {
            for (const [column, value] of line.entries()) {
                if (!fits(value)) {
                    continue;
                }

                const found = summed[row]?.[column] ?? null;
                count++;

                if (found instanceof Wrong) {
                    return found;
                }

                if (typeof found === 'number') {
                    numbers.push(found);
                }
            }
        }

        return run(numbers, count);
    };

/** What `">5"`, `"<>Tea"` or `"Te*"` asks of a cell. */
function fitting(wanted: Good): (value: Value) => boolean {
    const [, mark = '=', rest = ''] = /^(<=|>=|<>|=|<|>)?(.*)$/su.exec(toText(wanted)) ?? [];
    const number = rest.trim() ? Number(rest) : NaN;

    if (Number.isFinite(number)) {
        return (value) => (typeof value === 'number' ? holds(mark, value - number) : mark === '<>');
    }

    const text = rest.toLowerCase();

    return (value) => {
        if (value instanceof Wrong) {
            return false;
        }

        const found = typeof value === 'string' ? value.toLowerCase() : toText(value).toLowerCase();

        if (mark === '=' || mark === '<>') {
            return matches(found, text) === (mark === '=');
        }

        return typeof value === 'string' && holds(mark, found < text ? -1 : found > text ? 1 : 0);
    };
}

/** Whether a text is like a pattern, where `*` is anything and `?` is one character. It never takes long. */
function matches(text: string, pattern: string): boolean {
    let [at, in_, star, from] = [0, 0, -1, 0];

    while (at < text.length) {
        if (pattern[in_] === '*') {
            star = in_++;
            from = at;
        } else if (in_ < pattern.length && (pattern[in_] === '?' || pattern[in_] === text[at])) {
            at++;
            in_++;
        } else if (star >= 0) {
            in_ = star + 1;
            at = ++from;
        } else {
            return false;
        }
    }

    return /^\**$/.test(pattern.slice(in_));
}

/** Away from zero at a half, and right for 1.005, which binary can't hold. */
function round(number: number, digits: number, way: (value: number) => number): number {
    const places = Math.max(-300, Math.min(300, Math.trunc(digits)));
    const moved = Number(`${Math.abs(number).toPrecision(15)}`) * 10 ** places;

    // There's nothing to round that far down...
    if (!Number.isFinite(moved)) {
        return number;
    }

    return (Math.sign(number) * way(Number(moved.toPrecision(15)))) / 10 ** places;
}

const ANY = 255;

/** The least and the most it takes, and what it does. `sheets::FUNCTIONS` has the same names. */
const FUNCTIONS = new Map<string, [number, number, Run]>([
    ['ABS', [1, 1, ofEach((number = 0) => Math.abs(number))]],
    ['AND', [1, ANY, ofFlags((flags) => flags.every(Boolean))]],
    ['AVERAGE', [1, ANY, ofNumbers(average)]],
    ['AVERAGEIF', [2, 3, where(average)]],
    [
        'CONCATENATE',
        [
            1,
            ANY,
            (taken) => taken.reduce<Value>((text, one) => combine('&', text, single(one)), ''),
        ],
    ],
    [
        'COUNT',
        [1, ANY, (taken) => taken.flat(2).filter((value) => typeof value === 'number').length],
    ],
    ['COUNTA', [1, ANY, (taken) => taken.flat(2).filter((value) => value !== null).length]],
    ['COUNTIF', [2, 2, where((_, count) => count)]],
    // `call` does these two, because they don't always work out all they get...
    ['IF', [2, 3, () => BROKEN]],
    ['IFERROR', [2, 2, () => BROKEN]],
    ['LEN', [1, 1, ofText((text) => text.length)]],
    ['LOWER', [1, 1, ofText((text) => text.toLowerCase())]],
    ['MAX', [1, ANY, ofNumbers((all) => all.reduce((a, b) => Math.max(a, b), all[0] ?? 0))]],
    ['MEDIAN', [1, ANY, ofNumbers(median)]],
    ['MIN', [1, ANY, ofNumbers((all) => all.reduce((a, b) => Math.min(a, b), all[0] ?? 0))]],
    [
        'MOD',
        [
            2,
            2,
            ofEach((number = 0, by = 0) =>
                by === 0 ? new Wrong('#DIV/0!') : number - by * Math.floor(number / by),
            ),
        ],
    ],
    [
        'NOT',
        [
            1,
            1,
            ([one = null]) => {
                const flag = toFlag(single(one));

                return flag instanceof Wrong ? flag : !flag;
            },
        ],
    ],
    ['OR', [1, ANY, ofFlags((flags) => flags.some(Boolean))]],
    ['ROUND', [1, 2, ofEach((number = 0, digits = 0) => round(number, digits, Math.round))]],
    ['ROUNDDOWN', [1, 2, ofEach((number = 0, digits = 0) => round(number, digits, Math.floor))]],
    ['ROUNDUP', [1, 2, ofEach((number = 0, digits = 0) => round(number, digits, Math.ceil))]],
    ['SUM', [1, ANY, ofNumbers(total)]],
    ['SUMIF', [2, 3, where(total)]],
    ['SUMPRODUCT', [1, ANY, products]],
    ['TRIM', [1, 1, ofText((text) => text.trim().replaceAll(/ +/g, ' '))]],
    ['UPPER', [1, 1, ofText((text) => text.toUpperCase())]],
]);

export const FUNCTION_NAMES = [...FUNCTIONS.keys()];

function average(numbers: number[]): Value {
    return numbers.length > 0 ? total(numbers) / numbers.length : new Wrong('#DIV/0!');
}

function median(numbers: number[]): Value {
    const sorted = numbers.toSorted((a, b) => a - b);
    const middle = sorted.length / 2;
    const [low, high] = [sorted[Math.ceil(middle) - 1], sorted[Math.floor(middle)]];

    return low === undefined || high === undefined ? NO_NUMBER : (low + high) / 2;
}

function products(taken: Taken[]): Value {
    const areas = taken.map((one) => (Array.isArray(one) ? one : [[one]]));
    const [first = []] = areas;
    let sum = 0;

    if (
        areas.some((area) => area.length !== first.length || area[0]?.length !== first[0]?.length)
    ) {
        return NO_VALUE;
    }

    for (const [row, line] of first.entries()) {
        for (const column of line.keys()) {
            let product = 1;

            for (const area of areas) {
                const value = area[row]?.[column] ?? null;

                if (value instanceof Wrong) {
                    return value;
                }

                product *= typeof value === 'number' ? value : 0;
            }

            sum += product;
        }
    }

    return sum;
}
