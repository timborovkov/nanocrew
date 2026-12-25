import { describe, expect, test } from 'bun:test';

import {
    barRoom,
    isNumeric,
    keyed,
    labelStep,
    linePath,
    revealed,
    savedPage,
    scaleOf,
    searchPages,
    shortTitle,
    withUnit,
} from '@/lib/pages';
import type { ListedPage } from '@/lib/pages';
import type { ToolUse } from '@/lib/types';

function use(tool: string, value: unknown, rest: Partial<ToolUse> = {}): ToolUse {
    return {
        tool,
        arguments: {},
        output: { value },
        failed: false,
        denied: false,
        ...rest,
    } as ToolUse;
}

const scale = (chart: 'bar' | 'line', ...values: (number | null)[]) =>
    scaleOf({ chart, series: [{ name: 'n', values }] });

describe('a page in the chat', () => {
    test('has a card once it was saved', () => {
        expect(savedPage(use('make_page', { page: 3 }))).toBe(3);
        expect(savedPage(use('change_page', { page: 3 }))).toBe(3);
        expect(savedPage(use('make_artifact', { page: 3 }))).toBe(3);
        expect(savedPage(use('change_artifact', { page: 3 }))).toBe(3);
    });

    test('has none if nothing was saved, or another tool says so', () => {
        expect(savedPage(use('make_page', 'Block 1: The `text` is missing.'))).toBeUndefined();
        expect(savedPage(use('make_page', { page: 3 }, { failed: true }))).toBeUndefined();
        expect(savedPage(use('make_page', { page: '3' }))).toBeUndefined();
        expect(savedPage(use('look_at_page', { page: 3 }))).toBeUndefined();
        expect(savedPage(use('make_page', null, { output: undefined }))).toBeUndefined();
    });
});

test('finds pages by any words of their title', () => {
    const pages = ['Kitchen report', 'Sales report'].map(
        (title, id) => ({ id, title }) as ListedPage,
    );

    expect(searchPages(pages, ' REPORT kit').map(({ id }) => id)).toEqual([0]);
    expect(searchPages(pages, '')).toHaveLength(2);
});

describe('a chart', () => {
    test('of bars starts at zero, below or above', () => {
        expect(scale('bar', 90, 100).ticks[0]).toBe(0);
        expect(scale('bar', -90, -100).ticks.at(-1)).toBe(0);
        expect(scale('bar', -5, 5).at(0)).toBe(0.5);
    });

    test('of lines may start higher, unless zero is near', () => {
        expect(scale('line', 90, 100).ticks[0]).toBeGreaterThan(0);
        expect(scale('line', 10, 100).ticks[0]).toBe(0);
    });

    test('has round ticks that hold every value', () => {
        expect(scale('bar', 1200, 3100).ticks).toEqual([0, 1000, 2000, 3000, 4000]);
        expect(scale('bar', 0.1, 0.3).ticks).toEqual([0, 0.1, 0.2, 0.3]);

        for (const values of [[0], [], [null], [5], [-5], [7, 7], [1e15, 1], [1e-9]]) {
            for (const chart of ['bar', 'line'] as const) {
                const { ticks, at } = scale(chart, ...values);

                expect(ticks.length).toBeGreaterThan(1);
                expect(ticks.length).toBeLessThan(8);

                for (const value of values) {
                    expect(at(value ?? 0)).toBeGreaterThanOrEqual(-1e-6);
                    expect(at(value ?? 0)).toBeLessThanOrEqual(1 + 1e-6);
                }
            }
        }
    });

    test('leaves a gap in a line where a value is missing', () => {
        expect(linePath([0, null, 1, 1], (value) => value)).toBe(
            'M12.50 100.00M62.50 0.00L87.50 0.00',
        );
    });

    test('shows as many labels as fit', () => {
        expect([5, 12, 13, 200].map((count) => labelStep(count, 12))).toEqual([1, 1, 2, 17]);
    });
});

test('writes a unit where it belongs', () => {
    expect(withUnit(1200, '$')).toBe('$1,200');
    expect(withUnit(-3.5, '€')).toBe('−€3.5');
    expect(withUnit(12, '%')).toBe('12%');
    expect(withUnit(12, 'orders')).toBe('12 orders');
    expect(withUnit(1200, null)).toBe('1,200');
    expect(withUnit(25_000, '$', true)).toBe('$25K');
});

test('knows a column of numbers', () => {
    const column = (...cells: string[]) =>
        isNumeric(
            cells.map((cell) => [cell]),
            0,
        );

    expect(column('$320', '1,200.50', '-', '')).toBe(true);
    expect(column('12%', '−3%')).toBe(true);
    expect(column('Paid', '3')).toBe(false);
    expect(column('')).toBe(false);
    expect(column('2026-01-02')).toBe(false);
});

test('tells items with the same name apart', () => {
    const keys = keyed(['a', '1 a', 'a'], (name) => name).map(({ key }) => key);

    expect(keys).toEqual(['1 a', '1 1 a', '2 a']);
    expect(new Set(keys).size).toBe(3);
});

describe('room for bars', () => {
    test('a few fit without scrolling', () => {
        expect(barRoom(8, 1)).toMatchObject({ spaced: true, scrolls: false });
        expect(barRoom(6, 3)).toMatchObject({ spaced: true, scrolls: false });
    });

    test('many lose their gaps, and scroll instead of disappearing', () => {
        const months = barRoom(24, 6);
        expect(months).toMatchObject({ spaced: false, scrolls: true });
        expect(months.group).toBe(18);
        expect(months.total).toBeGreaterThanOrEqual(24 * months.group);
        expect(barRoom(200, 6).total).toBeGreaterThanOrEqual(200 * 18);
    });
});

describe('characters that can’t be seen', () => {
    const hidden = 'a\u202Eb';

    test('are spelled out everywhere but in text', () => {
        const table = revealed({
            kind: 'table',
            title: hidden,
            columns: [hidden],
            rows: [[hidden]],
        });
        const cards = revealed({
            kind: 'cards',
            title: null,
            cards: [{ label: hidden, value: hidden, note: hidden, tone: null }],
        });
        const chart = revealed({
            kind: 'chart',
            title: hidden,
            chart: 'bar',
            unit: hidden,
            labels: [hidden],
            series: [{ name: hidden, values: [1] }],
        });

        for (const block of [table, cards, chart]) {
            expect(JSON.stringify(block)).not.toContain('\u202E');
        }

        expect(revealed({ kind: 'text', text: hidden })).toEqual({ kind: 'text', text: hidden });
    });
});

test('a long title still fits on one line', () => {
    expect(shortTitle('Weekly\nreport')).toBe('Weekly report');
    expect([...shortTitle('🍋'.repeat(60))]).toHaveLength(48);
    expect(shortTitle('Letter to the landlord about the heating and the broken window')).toBe(
        'Letter to the landlord about the heating and…',
    );
});
