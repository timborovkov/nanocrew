import { expect, test } from 'bun:test';

import {
    answered,
    answerNext,
    answersBeingSent,
    answersIn,
    dropReply,
    holds,
    inOne,
    pickedIn,
    quoteText,
    rewrite,
    wholeText,
} from '@/lib/replies';
import type { Words } from '@/lib/replies';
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
        quoteText({ key: '4-0', at: 0, original }, 'Pip');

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

const blank: Words = { replies: [], text: '', mentions: [] };
const about = (key: string, part?: string) => ({
    ...answered(message('assistant', key)),
    key,
    ...(part && { part }),
});
/** What's written under each. */
const under = (words: Words) =>
    answersBeingSent(words).map(({ quote, text }) => [quote?.key, text]);

test('each answer stays under what it’s for', () => {
    let words = answerNext({ ...blank, text: 'Yes' }, about('a'));
    words = answerNext(words, about('b', 'Which?'));
    expect(words.text).toBe('');
    // Pressing Reply twice changes nothing...
    expect(answerNext(words, about('b', 'Which?'))).toBe(words);

    words = answerNext({ ...words, text: 'Large' }, about('b', 'When?'));
    words = { ...words, text: 'Today' };
    expect(under(words)).toEqual([
        ['a', 'Yes'],
        ['b', 'Large'],
        ['b', 'Today'],
    ]);
    expect(wholeText(words)).toBe('Yes\n\nLarge\n\nToday');

    words = rewrite(words, 0, 'No', 2);
    expect(under(words)[0]).toEqual(['a', 'No']);
});

test('no words are lost with what they answered', () => {
    const three: Words = {
        replies: [{ ...about('a'), said: 'One' }, { ...about('b'), said: 'Two' }, about('c')],
        text: 'Three',
        mentions: [],
    };

    expect(under(dropReply(three, 2))).toEqual([
        ['a', 'One'],
        ['b', 'Two\nThree'],
    ]);
    expect(under(dropReply(three, 1))).toEqual([
        ['a', 'One\nTwo'],
        ['c', 'Three'],
    ]);
    expect(under(dropReply(three, 0))).toEqual([
        ['b', 'One\nTwo'],
        ['c', 'Three'],
    ]);
    expect(dropReply(answerNext({ ...blank, text: 'Hi' }, about('a')), 0)).toEqual({
        ...blank,
        text: 'Hi',
    });
});

test('a message that came back goes before the next one, with what each answers', () => {
    const plain = { ...blank, text: 'Plain' };
    const one = { ...answerNext(blank, about('a')), text: 'One' };
    const two = answerNext({ ...answerNext(blank, about('b')), text: 'Two' }, about('c'));

    expect(under(inOne(one, two))).toEqual([
        ['a', 'One'],
        ['b', 'Two'],
        ['c', ''],
    ]);
    expect(under(inOne(two, plain))).toEqual([
        ['b', 'Two'],
        ['c', 'Plain'],
    ]);
    expect(under(inOne(plain, two))).toEqual([
        ['b', 'Plain\nTwo'],
        ['c', ''],
    ]);
    expect(inOne(plain, plain).text).toBe('Plain\nPlain');
});

test('mentions stay with the answer they’re in', () => {
    const mention = { id: 7, name: 'Pip', at: 0 };
    const first = answerNext({ ...blank, text: '@Pip go', mentions: [mention] }, about('a'));
    const words = { ...answerNext(first, about('b')), text: '@Pip', mentions: [mention] };

    expect(pickedIn(words)).toEqual([7]);
    expect(dropReply(words, 1).mentions.map(({ at }) => at)).toEqual([0, 8]);
    expect(pickedIn({ ...rewrite(words, 0, 'go', 0), mentions: [] })).toEqual([]);
});

test('a sent message is cut where the next answer begins', () => {
    const quote = (key: string, at: number) => ({ key, at, original: null });

    expect(answersIn(' Hi ', [])).toEqual([{ id: 'all', quote: undefined, text: ' Hi ' }]);
    expect(answersIn('Yes\n\nLarge', [quote('a', 0), quote('a', 5), quote('c', 5)])).toEqual([
        { id: 'a 0', quote: quote('a', 0), text: 'Yes' },
        { id: 'a 1', quote: quote('a', 5), text: '' },
        { id: 'c 0', quote: quote('c', 5), text: 'Large' },
    ]);
});
