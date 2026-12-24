import { expect, test } from 'bun:test';

import { answered, quoteText } from '@/lib/replies';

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

    expect(quote({ by: 'user', writer: null, forwarded: false, text: 'Hi' })).toBe('You: Hi');
    expect(quote({ by: 'user', writer: null, forwarded: true, text: 'Hi' })).toBe('Forwarded: Hi');
    expect(quote({ by: 'assistant', writer: null, forwarded: false, text: 'Hi' })).toBe('Pip: Hi');
    expect(quote({ by: 'user', writer: 'Ben', forwarded: false, text: 'Hi' })).toBe('Ben: Hi');
    expect(quote(null)).toContain('removed');
});
