import { describe, expect, test } from 'bun:test';

import { duration, linesOf, passedCard } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import type { Card, Entry, PullRequest, ToolUse, Work } from '@/lib/types';

const used = (key: string, runId: number | null, change: Partial<ToolUse> = {}): Entry => ({
    kind: 'used',
    key,
    run_id: runId,
    id: key,
    tool: 'run_command',
    arguments: { command: key },
    output: { kind: 'json', value: { exit_code: 0, output: '' } },
    failed: false,
    denied: false,
    ...change,
});

const said = (key: string, by: 'user' | 'assistant' = 'assistant'): Entry => ({
    kind: 'said',
    key,
    by,
    text: key,
    trigger: 'message',
    files: [],
    replies: [],
});

const card = (messageId: number, ...ids: string[]): Card => ({
    message_id: messageId,
    person: null,
    questions: ids.map((id) => ({
        id,
        tool: 'run_command',
        arguments: { command: id },
        reason: null,
        entry: null,
        outdated: false,
        lent: false,
    })),
    offer: null,
    errand: null,
});

const work = (status: Work['status'], worked = 12_000): Work => ({
    status,
    worked_ms: worked,
    may_pass: false,
});

const lines = (entries: Entry[], options: Partial<Parameters<typeof linesOf>[1]> = {}): Line[] =>
    linesOf(entries, {
        cards: [],
        runs: { 1: work('completed') },
        folds: true,
        opened: new Set(),
        kept: new Set(),
        ...options,
    });

/** Each line in a word or two. */
const read = (shown: Line[]): string[] =>
    shown.map((line) => {
        switch (line.kind) {
            case 'said':
            case 'hidden':
                return line.key;
            case 'used':
                return `${line.use.key}${line.asked ? '?' : line.waits ? ' waits' : ''}`;
            case 'card':
                return `card ${line.card.message_id}`;
            case 'fold':
                return line.text;
            case 'pull':
                return `pull ${line.pull.id}`;
            case 'gap':
                return '…';
        }
    });

describe('a run that’s over', () => {
    const entries = [said('ask', 'user'), used('5-0', 1), said('5-1'), used('6-0', 1), said('7-0')];

    test('a page someone made is never folded', () => {
        const page = used('b', 1, {
            tool: 'make_page',
            output: { kind: 'json', value: { page: 3 } },
        });

        expect(read(lines([used('a', 1), page, used('c', 1)])).length).toBe(2);
    });

    test('folds its calls into one line', () => {
        expect(read(lines(entries))).toEqual(['ask', 'Done, 2 tools, 12s', '5-1', '7-0']);
    });

    test('shows each call in its own place once unfolded', () => {
        expect(read(lines(entries, { opened: new Set([1]) }))).toEqual([
            'ask',
            'Done, 2 tools, 12s',
            '5-0',
            '5-1',
            '6-0',
            '7-0',
        ]);
    });

    test('shows everything when nothing folds', () => {
        expect(read(lines(entries, { folds: false }))).toEqual(entries.map(({ key }) => key));
    });

    test('says how it ended', () => {
        const one = [used('5-0', 1)];

        for (const [status, text] of [
            ['stopped', 'Stopped, 1 tool, 12s'],
            ['failed', 'Failed, 1 tool, 12s'],
            ['waiting', 'Waiting for an OK, 1 tool, 12s'],
        ] as const) {
            expect(read(lines(one, { runs: { 1: work(status) } }))).toEqual([text]);
        }

        expect(read(lines(one, { runs: { 1: work('completed', 0) } }))).toEqual(['Done, 1 tool']);
    });
});

test('what an owner should see never folds', () => {
    const shown = [
        used('a', 1, { failed: true, output: { kind: 'text', value: 'No.' } }),
        used('b', 1, { denied: true, output: { kind: 'text', value: 'No.' } }),
        used('c', 1, { output: { kind: 'json', value: { exit_code: 2, output: '' } } }),
        used('d', 1, { output: { kind: 'json', value: { exit_code: null, output: '' } } }),
        used('e', 1, {
            tool: 'take_screenshot',
            output: { kind: 'json', value: { screenshot: 4 } },
        }),
        used('v', 1, {
            tool: 'record_screen',
            arguments: { action: 'stop' },
            output: { kind: 'json', value: { video: 4, screen: 'desktop', seconds: 12 } },
        }),
        used('f', 1, { output: null }),
        // Nobody knows how this one went...
        used('g', null),
    ];

    expect(read(lines(shown))).toEqual(['a', 'b', 'c', 'd', 'e', 'v', 'f', 'g']);
    expect(read(lines([...shown, used('h', 1)]))).toEqual([
        'Done, 8 tools, 12s',
        'a',
        'b',
        'c',
        'd',
        'e',
        'v',
        'f',
        'g',
    ]);
});

describe('a run at work', () => {
    const runs = { 1: work('running') };

    test('shows only its current call', () => {
        const entries = [used('5-0', 1), used('6-0', 1), used('7-0', 1, { output: null })];

        expect(read(lines(entries, { runs }))).toEqual(['Working, 3 tools', '7-0']);
        // Between two calls, the last one is still the news...
        expect(read(lines(entries.slice(0, 2), { runs }))).toEqual(['Working, 2 tools', '6-0']);
        expect(read(lines([...entries.slice(0, 2), said('7-0')], { runs }))).toEqual([
            'Working, 2 tools',
            '7-0',
        ]);
    });

    test('keeps a call someone unfolded', () => {
        const entries = [used('5-0', 1), used('6-0', 1, { output: null })];
        const [first] = lines(entries, { runs, folds: false });

        expect(read(lines(entries, { runs, kept: new Set([first?.key ?? '']) }))).toEqual([
            '5-0',
            '6-0',
        ]);
    });
});

test('a call keeps its key when it’s saved, and when it moves', () => {
    const before = [used('4-0', 1, { id: 'x' }), used('x', 1, { id: 'x', output: null })];
    const after = [used('4-0', 1, { id: 'x' }), said('5-0'), used('9-0', 1, { id: 'x' })];
    const keys = (entries: Entry[]) =>
        lines(entries, { folds: false }).flatMap((line) => (line.kind === 'used' ? line.key : []));

    expect(keys(after)).toEqual(keys(before));
    expect(new Set(keys(after)).size).toBe(2);
});

describe('a card', () => {
    const open = { output: null };
    const step = [used('5-0', 1, { id: 'a', ...open }), used('5-1', 1, { id: 'b', ...open })];
    const runs = { 1: work('waiting'), 2: work('completed') };

    test('comes right after its step, whatever was said since', () => {
        const shown = lines([...step, said('6-0', 'user'), said('7-0')], {
            cards: [card(5, 'a')],
            runs,
        });

        expect(read(shown)).toEqual(['5-0?', '5-1 waits', 'card 5', '6-0', '7-0']);
        expect(shown.find(({ kind }) => kind === 'card')).toMatchObject({ held: 1 });
        expect(passedCard(shown)?.message_id).toBe(5);
    });

    test('only needs you when it’s yours', () => {
        const other = { ...card(5), person: 'Ben' };
        const shown = lines([...step, said('9-0')], { cards: [other], runs });

        expect(read(shown)).toContain('card 5');
        expect(passedCard(shown)).toBeUndefined();
    });

    test('isn’t passed by anything while it’s the latest', () => {
        expect(passedCard(lines(step, { cards: [card(5, 'a')], runs }))).toBeUndefined();
        expect(passedCard(lines([said('5-0')]))).toBeUndefined();
    });

    test('comes first with its calls when its step isn’t on the page', () => {
        expect(read(lines([said('9-0')], { cards: [card(5, 'a')], runs }))).toEqual([
            '5-a?',
            'card 5',
            '9-0',
        ]);
    });
});

test('what a busy routine did besides keeps its place', () => {
    const hidden: Entry = { kind: 'hidden', key: 'hidden-4', routine: 'News', runs: 2 };

    expect(read(lines([hidden, said('8-0')]))).toEqual(['hidden-4', '8-0']);
});

test('a gap shows where messages are missing', () => {
    expect(read(lines([said('1-0'), said('8-0')], { gapsBefore: new Set(['8-0']) }))).toEqual([
        '1-0',
        '…',
        '8-0',
    ]);
});

test('duration is short', () => {
    expect([200, 12_400, 65_000, 7_260_000].map(duration)).toEqual(['1s', '12s', '1m 5s', '2h 1m']);
});

test('work that others do never folds', () => {
    const entries = [
        used('5-0', 1),
        used('5-1', 1, { tool: 'ask_nano', output: { kind: 'json', value: { exchange: 1 } } }),
        used('5-2', 1, { tool: 'split_off', output: { kind: 'json', value: { helpers: [] } } }),
        used('5-3', 1, { tool: 'give_files', output: { kind: 'json', value: { to: 'Pip' } } }),
        used('5-4', 1, { tool: 'give_files', output: { kind: 'json', value: { to: null } } }),
        used('5-5', 1, {
            tool: 'give_files',
            output: { kind: 'json', value: { to: null, files: [{ id: 3 }] } },
        }),
        said('6-0'),
    ];

    expect(read(lines(entries))).toEqual(['Done, 6 tools, 12s', '5-1', '5-2', '5-3', '5-5', '6-0']);
});

test('in a group, only its own words fold the last thing a nano did', () => {
    const by = (nano: number, entry: Entry): Entry => Object.assign(entry, { nano_id: nano });
    const runs = { 1: work('running') };
    const call = by(1, used('5-0', 1));

    expect(read(lines([call, by(2, said('6-0'))], { runs }))).toEqual(['5-0', '6-0']);
    expect(read(lines([call, by(1, said('6-0'))], { runs }))).toEqual(['Working, 1 tool', '6-0']);
});

describe('pull requests', () => {
    const pull = (id: number, callId: string | null, runId = 1): PullRequest => ({
        id,
        nano_id: 1,
        run_id: runId,
        call_id: callId,
        address: `https://github.com/mara/shop/pull/${id}`,
        repository: 'mara/shop',
        number: id,
        title: 'Keep the cart',
        state: 'open',
        checks: null,
        review: null,
        conflicts: false,
        additions: 1,
        deletions: 0,
        files: 1,
        head: 'a1',
        branch: 'cart',
        into_branch: 'main',
        on_github: true,
    });

    test('each has one card after the call that showed it, also when that’s folded', () => {
        const entries = [said('ask', 'user'), used('a', 1), used('b', 1), said('done')];

        expect(read(lines(entries, { pulls: [pull(3, 'a')] }))).toEqual([
            'ask',
            'Done, 2 tools, 12s',
            'pull 3',
            'done',
        ]);
    });

    test('one of a coding agent comes right after what woke the nano', () => {
        const entries = [said('run-1', 'user'), said('done')];

        expect(read(lines(entries, { pulls: [pull(3, null), pull(4, null)] }))).toEqual([
            'run-1',
            'pull 3',
            'pull 4',
            'done',
        ]);
    });

    test('one from a run that isn’t on the page has no card', () => {
        expect(read(lines([used('a', 1)], { pulls: [pull(3, 'a', 2), pull(4, null, 2)] }))).toEqual(
            ['Done, 1 tool, 12s'],
        );
    });
});

test('what a tool gave back is only read once, however often the chat is drawn', () => {
    let reads = 0;
    const output = {
        kind: 'json',
        get value() {
            reads += 1;

            return { exit_code: 0, output: 'done' };
        },
    } as ToolUse['output'];
    const entries = [used('a', 1, { output }), said('b')];

    lines(entries);
    const once = reads;
    lines(entries);

    expect(once).toBeGreaterThan(0);
    expect(reads).toBe(once);
});
