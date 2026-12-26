import { expect, test } from 'bun:test';

import { answered, holds, quoteText } from '@/lib/replies';
import cases from '../../../tests/fixtures/picked-words.json';

const message = (by: 'user' | 'assistant', text: string, names: string[] = []) => ({
    key: '4-0',
    by,
    text,
    files: names.map((name, id) => ({ id, name, size: 1, image: false, href: null })),
});

test('an answered message becomes one plain line', () => {
    const plan = '## The plan\n\n- **First**, see [the page](https://a.test)\n- Then `ls`';

    expect(answered(message('assistant', plan)).text).toBe('The plan First, see the page Then ls');
    // Only a nano writes Markdown...
    expect(answered(message('user', '2 ** 3\n# yes')).text).toBe('2 ** 3 # yes');
    expect([...answered(message('user', '👋'.repeat(300))).text]).toHaveLength(160);
});

test('a message with only files goes by their names', () => {
    expect(answered(message('user', '', ['a.png', 'b.csv'])).text).toBe('a.png, b.csv');
});

test('a quote says who wrote it, or that it’s gone', () => {
    const quote = (original: Parameters<typeof quoteText>[0]['original']) =>
        quoteText({ key: '4-0', original }, 'Pip');

    expect(quote({ by: 'user', writer: null, forwarded: false, text: 'Hi', is_part: false })).toBe(
        'You: Hi',
    );
    expect(quote({ by: 'user', writer: null, forwarded: true, text: 'Hi', is_part: false })).toBe(
        'Forwarded: Hi',
    );
    expect(
        quote({ by: 'assistant', writer: null, forwarded: false, text: 'Hi', is_part: false }),
    ).toBe('Pip: Hi');
    expect(quote({ by: 'user', writer: 'Ben', forwarded: false, text: 'Hi', is_part: false })).toBe(
        'Ben: Hi',
    );
    expect(
        quote({ by: 'assistant', writer: null, forwarded: false, text: 'Hi', is_part: true }),
    ).toBe('Pip: “Hi”');
    expect(quote(null)).toContain('removed');
});

test('an answer to some words is only about those', () => {
    const plan = message('assistant', '**Red** or blue?\n\nAnd which size?');

    expect(answered(plan, 'And which\nsize?')).toMatchObject({
        text: 'And which size?',
        part: 'And which\nsize?',
    });
    expect(answered(plan)).not.toHaveProperty('part');
});

test('only words that are in a message can be picked', () => {
    for (const { text, part, holds: isIn } of cases) {
        expect(holds(text, part), part).toBe(isIn);
    }
});
