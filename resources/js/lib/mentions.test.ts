import { expect, test } from 'bun:test';

import {
    addressed,
    afterMentions,
    choicesFor,
    fillMention,
    isPlainTyping,
    keepMentions,
    typedMention,
} from '@/lib/mentions';

import cases from '../../../tests/mentions.json';

const nano = (id: number, name: string) => ({
    id,
    name,
    color: '#0d7a64',
    glyph: id,
    picture: null,
});
const crew = [nano(1, 'Pip'), nano(2, 'Scout'), nano(3, 'Scout'), nano(4, 'Mary Ann')];
const choices = (text: string) =>
    choicesFor(typedMention(text, text.length), crew, true).map(
        (choice) => choice.nano?.id ?? 'all',
    );

test('typing @ offers everybody', () => {
    expect(choices('Hey @')).toEqual([1, 2, 3, 4, 'all']);
});

test('typing on narrows it down', () => {
    expect(choices('@sc')).toEqual([2, 3]);
    expect(choices('@Mary A')).toEqual([4]);
    expect(choices('@every')).toEqual(['all']);
});

test('a chat with one nano has no everyone', () => {
    const typed = (text: string) =>
        choicesFor(typedMention(text, text.length), crew, false).map(({ name }) => name);

    expect(typed('Ask @')).toEqual(['Pip', 'Scout', 'Scout', 'Mary Ann']);
    expect(typed('@every')).toEqual([]);
});

test('other text offers nothing', () => {
    for (const text of ['Pip', 'me@pi', '@Pip look', '@Pip\n', 'hi']) {
        expect(choices(text)).toEqual([]);
    }
});

test('picking fills in the name and one space', () => {
    expect(fillMention('Ask @sc about it', { at: 4, query: 'sc' }, 'Scout')).toEqual({
        text: 'Ask @Scout about it',
        cursor: 11,
    });
    expect(fillMention('@', { at: 0, query: '' }, 'Pip')).toEqual({ text: '@Pip ', cursor: 5 });
});

test('a picked mention lasts as long as its name does', () => {
    const first = { id: 2, name: 'Scout', at: 0 };
    const second = { id: 3, name: 'Scout', at: 11 };
    const both = '@Scout and @Scout go';
    const kept = (after: string, cursor: number) =>
        keepMentions([first, second], both, after, cursor).map(({ id, at }) => [id, at]);

    expect(kept('', 0)).toEqual([]);
    // Typing elsewhere moves them...
    expect(kept(`Hey ${both}`, 4)).toEqual([
        [2, 4],
        [3, 15],
    ]);
    expect(kept(`${both}!`, 21)).toEqual([
        [2, 0],
        [3, 11],
    ]);
    // Changing one name forgets that one only...
    expect(kept('@Scou and @Scout go', 5)).toEqual([[3, 10]]);
    expect(kept('@Scout and @Rex go', 15)).toEqual([[2, 0]]);
});

test('the cursor tells which of two equal names went', () => {
    const mentions = [
        { id: 2, name: 'Scout', at: 0 },
        { id: 3, name: 'Scout', at: 7 },
    ];
    const left = (cursor: number) =>
        keepMentions(mentions, '@Scout @Scout ', '@Scout ', cursor).map(({ id }) => id);

    expect(left(0)).toEqual([3]);
    expect(left(7)).toEqual([2]);
});

test('a message goes to whom the server would send it', () => {
    // The server's own test reads the same file...
    for (const { name, text, picked, members, to } of cases) {
        const named = members.map(([id, called]) => ({ id: Number(id), name: String(called) }));
        const everyone = named.map(({ id }) => id);

        expect([name, addressed(text, picked, named) ?? null]).toEqual([
            name,
            to === 'everyone' ? everyone : (to as number[] | null),
        ]);
    }
});

test('picking again replaces the pick that was there', () => {
    const first = { id: 2, name: 'Scout', at: 0 };
    const again = { id: 3, name: 'Scout', at: 0 };
    const other = { id: 4, name: 'Mary Ann', at: 11 };

    // They deleted the space after it, then picked the other one...
    expect(keepMentions([first], '@Scout', '@Scout ', 7, again)).toEqual([again]);
    expect(keepMentions([first], '@Scout and ', '@Scout and @Mary Ann ', 21, other)).toEqual([
        first,
        other,
    ]);
});

test('what comes after the names at the start can pick a skill', () => {
    const rest = (text: string) => text.slice(afterMentions(text, ['Pip', 'Pip Two']));

    expect(rest('@Pip /report')).toBe('/report');
    expect(rest('@pip two, @Everyone: /report May')).toBe('/report May');
    expect(rest('@Pip')).toBe('');

    for (const text of ['/report @Pip', ' /report', '@Rex /report', '@Pipa /report']) {
        expect(rest(text)).toBe(text);
    }
});

test('only words that become other words are plain typing', () => {
    expect(isPlainTyping('On', 'One')).toBe(true);
    expect(isPlainTyping('Look in src', 'Look in src/')).toBe(true);

    // The buttons and the lists depend on these...
    expect(isPlainTyping('', 'H')).toBe(false);
    expect(isPlainTyping('H', ' ')).toBe(false);
    expect(isPlainTyping('/st', '/sto')).toBe(false);
    expect(isPlainTyping('stop', '/stop')).toBe(false);
    expect(isPlainTyping('Ask ', 'Ask @')).toBe(false);
    expect(isPlainTyping('Ask @P', 'Ask P')).toBe(false);
});
