import { describe, expect, test } from 'bun:test';

import { linesOf } from '@/lib/activity';
import {
    chatStatus,
    currentEntries,
    isThinking,
    landing,
    newestOwn,
    startsOfTurns,
} from '@/lib/chat';
import type { Chat, Draft, Entry, ToolUse } from '@/lib/types';

const tool = (id: string, output: string | null = null): ToolUse => ({
    key: id,
    run_id: 1,
    id,
    tool: 'run_command',
    arguments: { command: 'ls' },
    output: output === null ? null : { kind: 'text', value: output },
    failed: false,
    denied: false,
});

const draft = (version: number, text = '', tools: ToolUse[] = []): Draft => ({
    version,
    run_id: 1,
    text,
    tools,
});

const chat = (entries: Entry[], saved: Draft = draft(1)): Chat => ({
    entries,
    runs: {},
    cards: [],
    teamwork: { exchanges: [], waiting_for: [], is_own: false, stuck: null },
    subagents: [],
    pulls: [],
    pass: 'NO_RESPONSE',
    queued: [],
    queue: { is_busy: false, asker: null, paused: null, problem: null, messages: [] },
    goal: null,
    meetings: [],
    calls: [],
    commands: [],
    coding: [],
    draft: saved,
    working: true,
    starting_computer: false,
    error: null,
    note: null,
});

const said = (text: string): Entry => ({
    kind: 'said',
    key: text,
    by: 'assistant',
    text,
    trigger: 'message',
    files: [],
    replies: [],
});

describe('currentEntries', () => {
    test('adds what is being written after what is saved', () => {
        const entries = currentEntries(chat([said('Hi')]), draft(2, 'Looking', [tool('a')]));

        expect(entries.map(({ key }) => key)).toEqual(['Hi', 'draft', 'a']);
    });

    test('shows a step once when it was saved while its tools still run', () => {
        const entries = currentEntries(
            chat([said('Looking'), { kind: 'used', ...tool('a') }]),
            draft(2, 'Looking', [tool('a', 'file.txt')]),
        );

        expect(entries).toHaveLength(2);
        expect(entries[1]).toMatchObject({ id: 'a', output: { value: 'file.txt' } });
    });

    test('ignores a streamed draft older than the one the page loaded with', () => {
        expect(currentEntries(chat([said('Done')], draft(5)), draft(4, 'Do'))).toHaveLength(1);
    });

    test('keeps calls apart when a provider uses the same ID again', () => {
        const entries = currentEntries(
            chat([
                { kind: 'used', ...tool('call_0', 'old') },
                { kind: 'used', ...tool('call_0') },
            ]),
            draft(2, '', [tool('call_0', 'new')]),
        );

        expect(entries).toMatchObject([{ output: { value: 'old' } }, { output: { value: 'new' } }]);

        const next = currentEntries(
            chat([{ kind: 'used', ...tool('call_0', 'old') }]),
            draft(2, 'Again', [tool('call_0')]),
        );

        expect(next).toMatchObject([
            { output: { value: 'old' } },
            { text: 'Again' },
            { output: null },
        ]);

        const other = { ...tool('call_0', 'new'), arguments: { command: 'pwd' } };

        expect(
            currentEntries(
                chat([{ kind: 'used', ...tool('call_0', 'old') }]),
                draft(2, '', [other]),
            ),
        ).toHaveLength(2);
    });

    test('never takes a call of another run for its own', () => {
        const waiting = { kind: 'used', ...tool('call_0'), run_id: 7 } as const;
        const entries = currentEntries(chat([waiting]), draft(2, '', [tool('call_0', 'new')]));

        expect(entries).toMatchObject([
            { run_id: 7, output: null },
            { run_id: 1, output: { value: 'new' } },
        ]);

        const older = { ...waiting, run_id: null };

        expect(currentEntries(chat([older]), draft(2, '', [tool('call_0', 'new')]))).toHaveLength(
            1,
        );
    });

    test('never replaces a saved result', () => {
        const entries = currentEntries(
            chat([{ kind: 'used', ...tool('a', 'saved') }]),
            draft(2, '', [tool('a', 'drafted')]),
        );

        expect(entries[0]).toMatchObject({ output: { value: 'saved' } });
    });
});

test('chatStatus says what matters most first', () => {
    const idle = { ...chat([]), working: false };
    const asked = {
        id: 'a',
        tool: 'run_command',
        arguments: {},
        reason: null,
        entry: null,
        outdated: false,
        lent: false,
    };
    const card = { message_id: 3, questions: [asked], person: null, offer: null, errand: null };

    expect(chatStatus(idle)).toBe('Ready');
    expect(chatStatus({ ...idle, teamwork: { ...idle.teamwork, waiting_for: ['Rex'] } })).toBe(
        'Waiting',
    );
    expect(chatStatus({ ...idle, working: true })).toBe('Working');
    expect(chatStatus({ ...idle, working: true, cards: [card] })).toBe('Needs your OK');
});

describe('what was just sent', () => {
    const own = (key: string, writer: string | null = null): Entry =>
        ({ ...said(key), by: 'user', writer }) as Entry;

    test('is the same message once a newer one of theirs is there', () => {
        const before = [own('one'), said('Hi'), own('from Jonas', 'Jonas')];
        const after = newestOwn(before);

        expect(after).toBe('one');
        expect(landing({ after }, newestOwn(before))).toBeUndefined();
        expect(landing({ after }, newestOwn([...before, own('two')]))).toBe('two');
        expect(landing({ after }, newestOwn(before, [{ key: 'queued' }]))).toBe('queued');
        expect(landing(undefined, 'two')).toBeUndefined();
    });
});

describe('the turns of a nano', () => {
    const lines = (entries: Entry[]) =>
        linesOf(entries, {
            cards: [],
            runs: { 1: { status: 'running' } as unknown as Chat['runs'][string] },
            folds: false,
            opened: new Set(),
            kept: new Set(),
        });
    const used = (id: string, output: string | null): Entry => ({
        ...tool(id, output),
        kind: 'used',
    });
    const own: Entry = { ...said('Question'), by: 'user', at: 'then' } as Entry;
    const saved: Entry = { ...said('Answer'), at: 'then' } as Entry;

    test('begin where it takes over', () => {
        const all = lines([own, saved, used('a', 'x'), { ...own, key: 'two' }, used('b', 'x')]);

        expect(startsOfTurns(all).size).toBe(2);
        expect(startsOfTurns(all)).toContain('Answer');
    });

    test('it thinks until there is something to see', () => {
        expect(isThinking(true, lines([own]))).toBe(true);
        expect(isThinking(true, lines([own, used('a', 'done')]))).toBe(true);
        expect(isThinking(true, lines([own, said('Being written')]))).toBe(false);
        expect(isThinking(false, lines([own]))).toBe(false);
    });
});
