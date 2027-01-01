import { expect, test } from 'bun:test';

import {
    cardsOf,
    currentLines,
    goesTo,
    groupStatus,
    isBusy,
    namedIn,
    nanosOf,
    reseat,
    seatedAfter,
    sentTo,
    thinking,
} from '@/lib/groups';
import { isPassing } from '@/lib/chat';
import { linesOf } from '@/lib/activity';
import type { Card, GroupChat, Line, Seated } from '@/lib/types';

const draft = (text: string, version = 1) => ({
    version,
    run_id: null,
    text,
    tools: [],
});

const member = (id: number, name: string, more: Partial<Seated> = {}): Seated => ({
    id,
    name,
    color: '#0d7a64',
    picture: null,
    glyph: id,
    archived: false,
    working: false,
    starting_computer: false,
    draft: draft(''),
    cards: [],
    error: null,
    note: null,
    ...more,
});

const asked = {
    id: 'a',
    tool: 'run_command',
    arguments: { command: 'ls' },
    reason: null,
    entry: null,
    skill: null,
    outdated: false,
    lent: false,
};

const card = (message_id: number, tool = 'run_command'): Card => ({
    message_id,
    person: null,
    questions: [{ ...asked, tool }],
    offer: null,
    errand: null,
});

const line = (key: string, nano_id: number | null, recipients: number[] = []): Line => ({
    kind: 'said',
    key,
    by: nano_id ? 'assistant' : 'user',
    text: key,
    trigger: 'group',
    files: [],
    replies: [],
    at: '2026-12-24T12:00:00Z',
    nano_id,
    author: nano_id ? 'Pip' : null,
    recipients,
});

const chat = (members: Seated[], lines: Line[] = []): GroupChat => ({
    lines,
    runs: {},
    members,
    teamwork: { exchanges: [], waiting_for: [], is_own: false, stuck: null },
    subagents: [],
    pulls: [],
    asking: null,
    queue: { is_busy: false, asker: null, paused: null, problem: null, messages: [] },
    quiet: false,
    pass: 'NO_RESPONSE',
});

test('everyone who is writing gets a line of their own', () => {
    const lines = currentLines(
        chat(
            [
                member(1, 'Pip', { working: true, draft: draft('Old') }),
                member(2, 'Scout', { working: true, draft: draft('Hello') }),
                member(3, 'Rex', { draft: draft('Left over') }),
            ],
            [line('m1', null)],
        ),
        (id) => (id === 1 ? draft('New', 2) : undefined),
    );

    expect(lines.map(({ key, author }) => [key, author])).toEqual([
        ['m1', null],
        ['1-draft', 'Pip'],
        ['2-draft', 'Scout'],
    ]);
    expect(lines[1]).toMatchObject({ text: 'New' });
});

test('a nano that stays out of it never shows', () => {
    const passes = [
        'N',
        'NO',
        'NO_RESP',
        '**NO_',
        '`NO_RESPONSE`',
        '_NO_RESPONSE_',
        'NO_RESPONSE_',
    ];
    const answers = ['42', '1,250.75', '3. ', '👍', '**', '', 'No', 'NOW', 'NO way', 'Nope, NO'];

    expect(passes.filter((text) => !isPassing(text, 'NO_RESPONSE'))).toEqual([]);
    expect(answers.filter((text) => isPassing(text, 'NO_RESPONSE'))).toEqual([]);

    const members = [member(1, 'Pip', { working: true, draft: draft('NO_RES') })];
    const lines = currentLines(chat(members), () => undefined);

    expect(lines).toEqual([]);
    expect(thinking(members, lines)).toEqual(members);
});

test('a nano that has to answer shows whatever it writes', () => {
    const linesIn = (may_pass: boolean) => {
        const members = [member(1, 'Pip', { working: true, draft: { ...draft('NO'), run_id: 7 } })];
        const runs = { 7: { status: 'running' as const, worked_ms: 0, may_pass } };

        return currentLines({ ...chat(members), runs }, () => undefined);
    };

    expect(linesIn(false)).toMatchObject([{ text: 'NO' }]);
    expect(linesIn(true)).toEqual([]);
});

test('a message to some says who, and one to everyone does not', () => {
    const members = [member(1, 'Pip'), member(2, 'Scout'), member(3, 'Rex', { archived: true })];

    expect(sentTo(line('a', null, [2]), members).map(({ name }) => name)).toEqual(['Scout']);
    expect(sentTo(line('a', null, [1, 2]), members)).toEqual([]);
});

test('a message being written says who it is for', () => {
    const members = [member(1, 'Pip'), member(2, 'Scout')];
    const to = (text: string, asking: number | null = null) =>
        goesTo(text, [], { members, asking }).map(({ name }) => name);

    expect(to('@Pip hello')).toEqual(['Pip']);
    expect(to('hello')).toEqual([]);
    expect(to('Friday', 2)).toEqual(['Scout']);
    expect(to('@Pip Friday', 2)).toEqual(['Pip']);
    expect(to(' ', 2)).toEqual([]);
    expect(to('@everyone hello', 2)).toEqual([]);

    // Whoever they answer, before whoever asked something...
    const answering = (text: string, ...nanos: number[]) =>
        goesTo(
            text,
            [],
            { members, asking: 1 },
            nanos.map((nano) => ({ nano })),
        ).map(({ name }) => name);
    expect(answering('Friday', 2)).toEqual(['Scout']);
    expect(answering('@Pip Friday', 2)).toEqual(['Pip']);
    expect(answering('Friday', 9)).toEqual(['Pip']);

    // An archived nano can't answer...
    const away = [...members, member(3, 'Rex', { archived: true })];
    const names = goesTo('@Rex and @Pip', [], { members: away, asking: null });
    expect(names.map(({ name }) => name)).toEqual(['Pip']);
});

test('only what someone changed is saved', () => {
    expect(reseat([1, 2], [2, 1])).toEqual({ join: [], leave: [] });
    expect(reseat([1, 2], [1, 3])).toEqual({ join: [3], leave: [2] });
});

test('a group that changes meanwhile keeps both changes', () => {
    const crew = [1, 2, 3, 4];
    const mine = { join: [3], leave: [2] };

    expect(seatedAfter([1, 2], crew, mine)).toEqual([1, 3]);
    // Someone else added one, or did the same already...
    expect(seatedAfter([1, 2, 4], crew, mine)).toEqual([1, 4, 3]);
    expect(seatedAfter([1, 3], crew, mine)).toEqual([1, 3]);
    // One that's gone doesn't count, whether it was in the group or picked for it...
    expect(seatedAfter([1], [1, 4], mine)).toEqual([1]);
    // An archived one is no longer in the crew, but stays in the group...
    expect(seatedAfter([1, 5], crew, mine)).toEqual([1, 5, 3]);
});

test('a group waiting for a nano elsewhere is busy', () => {
    const idle = chat([member(1, 'Pip')]);

    expect(isBusy(idle)).toBe(false);
    const waiting = { ...idle.teamwork, waiting_for: ['Rex'] };
    expect(isBusy({ ...idle, teamwork: { ...waiting, is_own: true } })).toBe(true);
    // What waits for someone else isn't yours to stop...
    expect(isBusy({ ...idle, teamwork: waiting })).toBe(false);
    expect(isBusy(chat([member(1, 'Pip', { cards: [card(4)] })]))).toBe(true);
});

test('the status says who is at it', () => {
    const busy = (id: number, name: string) => member(id, name, { working: true });

    expect(groupStatus(chat([member(1, 'Pip')]))).toBe('Ready');
    expect(groupStatus(chat([busy(1, 'Pip'), member(2, 'Scout')]))).toBe('Pip is working');
    expect(groupStatus(chat([busy(1, 'Pip'), busy(2, 'Scout')]))).toBe('Pip and Scout are working');
    expect(groupStatus(chat([busy(1, 'Pip'), member(2, 'Scout', { cards: [card(4)] })]))).toBe(
        'Needs your OK',
    );
    expect(groupStatus(chat([member(1, 'Pip', { cards: [card(4, 'request_takeover')] })]))).toBe(
        'Needs you',
    );
});

test('each line has the nano it came from', () => {
    const call = (nano_id: number, message: number, run_id: number): Line => ({
        kind: 'used',
        key: `${message}-a`,
        id: 'a',
        tool: 'run_command',
        run_id,
        arguments: {},
        output: { kind: 'json', value: { exit_code: 0 } },
        failed: false,
        denied: false,
        nano_id,
        author: 'Someone',
        recipients: [],
    });
    const members = [
        member(1, 'Pip', { cards: [card(3)] }),
        member(2, 'Scout', { cards: [card(8)] }),
    ];
    const lines = [line('group-1', null), call(1, 5, 11), call(2, 6, 12), line('group-2', 2)];
    const shown = linesOf(lines, {
        cards: cardsOf(members.toReversed()),
        runs: {
            11: { status: 'completed', worked_ms: 1000, may_pass: false },
            12: { status: 'completed', worked_ms: 1000, may_pass: false },
        },
        folds: true,
        opened: new Set([12]),
        kept: new Set(),
    });
    const nanos = nanosOf(shown, lines, members);

    // Both cards are for steps from before what's on the page...
    expect(shown.map(({ key, kind }) => [kind, nanos.get(key)])).toEqual([
        ['used', 1],
        ['card', 1],
        ['used', 2],
        ['card', 2],
        ['said', undefined],
        ['fold', 1],
        ['fold', 2],
        ['used', 2],
        ['said', 2],
    ]);
});

test('a message that names a nano says whom, also an archived one', () => {
    const members = [member(1, 'Pip'), member(2, 'Scout'), member(3, 'Rex', { archived: true })];
    const named = (text: string) => namedIn(text, [], members);

    expect(named('Lunch, @Ben?')).toBeUndefined();
    expect(named('Ask ben@pip.example')).toBeUndefined();
    expect(named('@Scout and @rex, hello')).toBe('Scout and Rex');
    expect(named('@everyone lunch?')).toBe('every nano');
});
