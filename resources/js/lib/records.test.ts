import { describe, expect, test } from 'bun:test';

import {
    asChart,
    changed,
    clashes,
    columnsOf,
    fieldErrors,
    figureCards,
    formKey,
    picksOf,
    problemOf,
    readLooks,
    shownValue,
} from './records';
import type { FieldKind, ListField, ListRecord } from './records';

function field(kind: FieldKind, more: Partial<ListField> = {}): ListField {
    return {
        id: 'f1',
        name: 'A',
        kind,
        choices: [],
        currency: null,
        list: null,
        options: [],
        ...more,
    };
}

function record(id: number, values: Record<string, string>): ListRecord {
    return { id, version: 1, title: 'A', values };
}

describe('records', () => {
    test('shows a value by its kind', () => {
        expect(shownValue(field('money', { currency: 'EUR' }), '1234.50')).toBe('€1,234.50');
        expect(shownValue(field('number'), '0.125')).toBe('0.125');
        expect(shownValue(field('date'), '2026-03-09')).toBe('Mar 9, 2026');
        expect(shownValue(field('yes_no'), 'no')).toBe('No');
        expect(shownValue(field('text'), 'Tea\u202E')).toBe('Tea⟨U+202E⟩');
        expect(shownValue(field('text'), undefined)).toBe('');

        const link = field('link', { options: [{ id: 7, title: 'Ada\u200B' }] });
        expect(shownValue(link, '7')).toBe('Ada⟨U+200B⟩');
        expect(shownValue(link, '8')).toBe('Deleted');
    });

    test('offers what a link can lead to, with the one it has', () => {
        const link = field('link', { list: 3, options: [{ id: 1, title: 'Old' }] });
        const all = { 3: [{ id: 7, title: 'Ada' }], 4: [{ id: 8, title: 'Bob' }] };

        expect(picksOf(link, undefined).map(({ id }) => id)).toEqual([1]);
        expect(picksOf(link, all).map(({ id }) => id)).toEqual([1, 7]);
        expect(picksOf({ ...link, options: [{ id: 7, title: 'Ada' }] }, all)).toHaveLength(1);
        expect(picksOf(field('text'), all)).toEqual([]);
    });

    test('gives every form a key of its own', () => {
        expect(formKey()).toMatch(/^[0-9a-f]{32}$/);
        expect(formKey()).not.toBe(formKey());
    });

    test('saves only what someone changed', () => {
        expect(
            changed({ f1: 'Tea ', f2: '3', f3: '', f4: '' }, { f1: 'Tea', f2: '2', f3: '1' }),
        ).toEqual({ f2: '3', f3: '' });
    });

    test('knows which of someone’s changes somebody else got in the way of', () => {
        const seen = { f1: 'Tea', f2: '2', f3: 'a' };
        const others = (edits: Record<string, string>, now: Record<string, string>) => [
            ...clashes(edits, seen, now),
        ];

        expect(others({ f1: 'Oats' }, seen)).toEqual([]);
        // Another field changed, or the same one to the same thing...
        expect(others({ f1: 'Oats' }, { ...seen, f2: '3' })).toEqual([]);
        expect(others({ f1: 'Oats' }, { ...seen, f1: 'Oats' })).toEqual([]);
        expect(others({ f1: 'Oats', f3: '' }, { ...seen, f1: 'Rice' })).toEqual(['f1']);
        expect(others({ f3: 'b' }, { f1: 'Tea' })).toEqual(['f3']);
    });

    test('puts each refusal where it belongs', () => {
        const errors = { 'values.f2': 'Write a number.', version: 'It changed.' };

        expect(fieldErrors(errors)).toEqual({ f2: 'Write a number.' });
        expect(problemOf(errors)).toBe('It changed.');
        expect(problemOf({ 'values.f2': 'Write a number.' })).toBeUndefined();
    });

    test('reads any address', () => {
        const looks = encodeURIComponent('{"1":{"find":"tea"}}');

        expect(readLooks(`/pages/1?looks=${looks}`)).toEqual({ '1': { find: 'tea' } });
        expect(readLooks('/pages/1?looks={')).toEqual({});
        expect(readLooks('/pages/1?looks=null')).toEqual({});
        expect(readLooks('/pages/1')).toEqual({});
    });

    test('has a column for every choice, and for what fits none', () => {
        const steps = field('choice', { choices: ['New', 'Won'] });
        const shape = (records: ListRecord[]) =>
            columnsOf(steps, records).map((one) => [one.choice, one.records.length]);

        expect(shape([])).toEqual([
            ['New', 0],
            ['Won', 0],
        ]);
        expect(shape([record(1, { f1: 'Won' }), record(2, {}), record(3, { f1: 'Lost' })])).toEqual(
            [
                ['', 1],
                ['New', 0],
                ['Won', 1],
                ['Lost', 1],
            ],
        );
    });

    test('makes cards and a chart of figures', () => {
        expect(
            figureCards([
                { label: 'Spent', value: 12.5, currency: 'EUR' },
                { label: 'Average', value: null, currency: 'EUR' },
                { label: 'Trips', value: 1200, currency: null },
            ]).map(({ value }) => value),
        ).toEqual(['€12.50', '–', '1,200']);

        const chart = asChart(null, {
            chart: 'bar',
            labels: ['2026-03'],
            series: [{ name: 'Amount\u200B', values: [3] }],
            currency: 'CHF',
            months: true,
        });
        expect(chart).toMatchObject({ unit: 'CHF', labels: ['Mar 2026'] });
        expect(chart.series[0]?.name).toBe('Amount⟨U+200B⟩');
    });
});
