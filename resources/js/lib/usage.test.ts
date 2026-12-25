import { expect, test } from 'bun:test';

import type { Figures } from '@/lib/types';
import { answers, barAfter, bars, choicesOf, input, money, spend } from '@/lib/usage';

function used(input_tokens: number, more: Partial<Figures> = {}): Figures {
    return {
        calls: 1,
        input_tokens,
        cached_tokens: 0,
        output_tokens: 0,
        cost: 0,
        plan_value: 0,
        unpriced: 0,
        seconds: 0,
        characters: 0,
        ...more,
    };
}

test('a cost says when it is incomplete or tiny', () => {
    expect(money(0)).toBe('$0.00');
    expect(money(0.004)).toBe('<$0.01');
    expect(spend(used(1, { cost: 1.5 }))).toBe('$1.50');
    expect(spend(used(1, { cost: 1.5, unpriced: 2 }))).toBe('$1.50+');
    expect(spend(used(1, { unpriced: 1 }))).toBe('—');
});

test('speaking counts in minutes', () => {
    expect(input(used(1200))).toBe('1.2K');
    expect(input(used(0))).toBe('0');
    expect(input(used(0, { seconds: 20 }))).toBe('1 min');
    expect(input(used(0, { seconds: 200 }))).toBe('3 min');
    expect(input(used(0, { characters: 1500 }))).toBe('1.5K letters');
});

test('a report only answers the choices it was made for', () => {
    const report = { range: 'week', nano: 3, model: null } as const;
    const shown = choicesOf(report);

    expect(shown).toEqual({ range: 'week', nano: '3', model: '' });
    expect(answers(report, shown)).toBe(true);
    expect(answers(report, { ...shown, range: 'today' })).toBe(false);
    expect(answers(report, { ...shown, nano: '' })).toBe(false);
});

test('days without use are there too', () => {
    const shown = bars({
        from: '2026-02-27',
        to: '2026-03-02',
        days: [
            { date: '2026-02-28', ...used(1000) },
            { date: '2026-03-02', ...used(1) },
        ],
    });

    expect(shown.map(({ label }) => label)).toEqual(['Feb 27', 'Feb 28', 'Mar 1', 'Mar 2']);
    expect(shown.map(({ height }) => height)).toEqual([0, 100, 0, 4]);
});

test('a long history goes by month', () => {
    const shown = bars({
        from: null,
        to: '2026-04-02',
        days: [
            { date: '2026-01-30', ...used(10) },
            { date: '2026-01-31', ...used(30) },
            { date: '2026-04-01', ...used(20) },
        ],
    });

    expect(shown.map(({ label }) => label)).toEqual([
        'Jan 2026',
        'Feb 2026',
        'Mar 2026',
        'Apr 2026',
    ]);
    expect(shown.map(({ tokens }) => tokens)).toEqual([40, 0, 0, 20]);
});

test('nothing used shows no chart', () => {
    expect(bars({ from: '2026-01-01', to: '2026-01-30', days: [] })).toEqual([]);
});

test('the arrow keys stay within the chart', () => {
    const go = (key: string, index: number) => barAfter(key, index, 3);

    expect([go('ArrowLeft', 0), go('ArrowLeft', 2)]).toEqual([0, 1]);
    expect([go('ArrowRight', 0), go('ArrowRight', 2)]).toEqual([1, 2]);
    expect([go('Home', 1), go('End', 1), go('a', 1)]).toEqual([0, 2, 1]);
});
