import { describe, expect, test } from 'bun:test';

import {
    changedLines,
    changesIn,
    findChoices,
    lookAt,
    skillNote,
    slashQuery,
    stillClosedAt,
    telegramNote,
    sourceLink,
    whoHas,
} from '@/lib/skills';
import type { ToolUse } from '@/lib/types';

const skills = ['weekly-report', 'report', 'groceries'].map((name) => ({ name, description: '' }));

test('a slash at the start looks for a skill until the name ends', () => {
    expect(slashQuery('/')).toBe('');
    expect(slashQuery('/rep')).toBe('rep');

    for (const text of ['', '/report ', '/report for May', 'look in /tmp', ' /report']) {
        expect(slashQuery(text)).toBeUndefined();
    }
});

test('a closed list opens again once something else was typed', () => {
    const closedAfter = (...typed: string[]) =>
        typed.reduce<string | undefined>(stillClosedAt, '/re');

    expect(closedAfter('/re', '/re')).toBe('/re');
    expect(closedAfter('/rep', '/re')).toBeUndefined();
    expect(closedAfter('', '/re')).toBeUndefined();
});

test('the exact name goes first, then names that start with what was typed', () => {
    const names = (query: string) => findChoices(skills, query).map(({ name }) => name);

    expect(names('Rep')).toEqual(['report', 'weekly-report']);
    expect(names('')).toHaveLength(3);
    expect(names('x')).toEqual([]);
    expect(
        findChoices([{ name: 'stop-loss' }, { name: 'stop' }], 'stop').map(({ name }) => name),
    ).toEqual(['stop', 'stop-loss']);
});

test('it says who has a skill', () => {
    const crew = [
        { id: 1, name: 'Pip' },
        { id: 2, name: 'Ada' },
    ];

    expect(whoHas({ all_nanos: true, nano_ids: [1] }, crew)).toBe('All your nanos');
    expect(whoHas({ all_nanos: false, nano_ids: [2, 1, 9] }, crew)).toBe('Pip, Ada');
    expect(whoHas({ all_nanos: false, nano_ids: [] }, crew)).toBe('No nano');
});

test('links keep to where they lead', () => {
    const source = { repository: 'acme/skills', branch: null, revision: 'abc', folder: 'a b/c?d' };

    expect(sourceLink(source)).toBe('https://github.com/acme/skills/tree/abc/a%20b/c%3Fd');
    expect(lookAt('https://github.com/a/b', '')).toBe(
        '/settings/skills/github?address=https%3A%2F%2Fgithub.com%2Fa%2Fb&folder=',
    );
});

describe('changed lines', () => {
    test('only what changed shows, with a little around it', () => {
        const before = '1\n2\n3\n4\n5\n6\n7\n8\n9';
        const after = '1\n2\n3\n4\nfive\n6\n7\n8\n9\n10';

        expect(changedLines(before, after)).toBe(
            ['…', '  3', '  4', '- 5', '+ five', '  6', '  7', '  8', '  9', '+ 10'].join('\n'),
        );
        expect(changedLines('a', 'a')).toBe('Everything stays the same.');
        expect(changedLines('', 'a\nb')).toBe('+ a\n+ b');
        expect(changedLines('a', '')).toBe('- a');
    });

    test('a line that moved is in both places', () => {
        expect(changedLines('a\nb\nc', 'b\nc\na')).toBe('- a\n  b\n  c\n+ a');
    });

    test('nothing in them stays hidden', () => {
        expect(changedLines('Send it.', 'Send\u200B it.')).toBe('- Send it.\n+ Send⟨U+200B⟩ it.');
    });

    test('a huge text counts as all new', () => {
        const long = (word: string) =>
            Array.from({ length: 2500 }, (_, line) => `${word} ${line}`).join('\n');

        expect(changedLines(long('a'), long('b')).split('\n')).toHaveLength(5000);
    });
});

test('files that come and go count as changes', () => {
    const skill = (files: [string, string][]) => ({
        name: 'report',
        description: 'For reports.',
        steps: 'Go.',
        files: files.map(([path, content]) => ({ path, content })),
    });

    expect(
        changesIn(
            skill([
                ['a.sh', '1'],
                ['b.sh', '1'],
                ['c.sh', '1'],
            ]),
            skill([
                ['a.sh', '1'],
                ['b.sh', '2'],
                ['d.sh', '1'],
            ]),
        ),
    ).toEqual([
        { title: 'b.sh', lines: '- 1\n+ 2' },
        { title: 'c.sh (deleted)', lines: '- 1' },
        { title: 'd.sh (new)', lines: '+ 1' },
    ]);
});

test('loading a skill takes one line', () => {
    const use: ToolUse = {
        key: 'a',
        id: 'a',
        tool: 'use_skill',
        run_id: null,
        arguments: { name: 'report' },
        output: null,
        failed: false,
        denied: false,
    };

    expect(skillNote(use)).toBe('Used the skill report');
    expect(skillNote({ ...use, failed: true })).toBe('Couldn’t load the skill report');
    expect(skillNote({ ...use, tool: 'save_skill' })).toBeUndefined();
});

test('a name that Telegram uses itself comes with a note', () => {
    expect(telegramNote('/Stop ')).toContain('In Telegram, /stop is a command');
    expect(telegramNote('stop-the-server')).toBeUndefined();
});
