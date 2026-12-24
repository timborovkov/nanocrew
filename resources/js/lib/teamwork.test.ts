import { expect, test } from 'bun:test';

import { approvalNote, exchangeIn, helpersOf, waitingText } from '@/lib/teamwork';
import type { Entry, Exchange, Helper, ToolUse } from '@/lib/types';

const exchange: Exchange = {
    id: 5,
    asker_id: 1,
    asker_name: 'Pip',
    asked_id: 2,
    asked_name: 'Scout',
    status: 'open',
    request: 'Where is it?',
    answer: null,
    problem: null,
    files: [{ id: 1, name: 'hat.png', size: 5, image: true, href: '/nanos/2/uploads/1' }],
    answer_files: [{ id: 2, name: 'map.csv', size: 5, image: false, href: '/nanos/1/uploads/2' }],
};

const use = (tool: string, value?: unknown): ToolUse => ({
    key: 'a',
    id: 'call-1',
    tool,
    run_id: null,
    arguments: {},
    output: value === undefined ? null : { kind: 'json', value },
    failed: false,
    denied: false,
});

const said = (trigger: 'request' | 'answer' | 'message', by: 'user' | 'assistant'): Entry => ({
    kind: 'said',
    key: 'b',
    by,
    text: 'Hi',
    trigger,
    exchange_id: trigger === 'message' ? null : 5,
    files: [],
    reply_to: null,
});

const helper = (id: number, run_id: number, call_id = 'call-1'): Helper => ({
    id,
    run_id,
    call_id,
    name: 'One',
    task: 'Do one',
    status: 'done',
    result: null,
});

test('each side of an exchange names the other nano', () => {
    const part = (entry: Entry, change = {}) => exchangeIn(entry, [{ ...exchange, ...change }]);
    const call: Entry = { kind: 'used', ...use('ask_nano', { exchange: 5 }) };

    expect(part(call)).toEqual({
        kind: 'sent',
        name: 'Scout',
        nanoId: 2,
        text: 'Where is it?',
        files: exchange.files,
        status: 'waiting',
    });
    expect(part(call, { status: 'failed' })?.status).toBe('failed');
    expect(part(said('request', 'user'))).toMatchObject({
        kind: 'received',
        name: 'Pip',
        nanoId: 1,
        text: 'Where is it?',
        files: exchange.files,
    });
    expect(part(said('answer', 'user'), { status: 'answered', answer: 'Here.' })).toMatchObject({
        kind: 'received',
        name: 'Scout',
        nanoId: 2,
        text: 'Here.',
        files: exchange.answer_files,
    });
    expect(part(said('answer', 'user'), { status: 'failed' })?.text).toContain('couldn’t answer');

    const failed = { status: 'failed', answer: 'Scout couldn’t finish.', problem: 'No credits.' };
    expect(part(said('answer', 'user'), failed)?.problem).toBe('No credits.');
    expect(part(said('request', 'user'), failed)?.problem).toBeNull();

    expect(part(said('request', 'assistant'))).toBeUndefined();
    expect(part(said('message', 'user'))).toBeUndefined();
    expect(part({ kind: 'used', ...use('ask_nano', 'None of them has that id.') })).toBeUndefined();
});

test('a call finds its own helpers', () => {
    const helpers = [helper(1, 1), helper(2, 2), helper(3, 2), helper(4, 2, 'call-2')];
    const ids = (call: ToolUse) => helpersOf(call, helpers).map(({ id }) => id);

    expect(ids(use('split_off', { helpers: [{ helper: 1 }] }))).toEqual([1]);
    expect(ids(use('split_off'))).toEqual([2, 3]);
    expect(helpersOf(use('split_off'), [])).toEqual([]);
});

test('a card says who it is for and where', () => {
    expect(approvalNote('Pip', null)).toBeNull();
    expect(approvalNote('Pip', null, 'Launch')).toBeNull();
    expect(approvalNote('Scout', { from: 'Pip', through: null, group: 'Launch' }, 'Launch')).toBe(
        'Scout needs this for Pip.',
    );
    expect(approvalNote('Scout', { from: 'Pip', through: null, group: 'Launch' })).toBe(
        'Scout needs this for Pip, in Launch.',
    );
    expect(approvalNote('Rex', { from: 'Pip', through: 'Scout', group: null })).toBe(
        'Rex needs this for Pip, through Scout.',
    );
});

test('a chat says who it waits for', () => {
    const waiting = (names: string[]) =>
        waitingText({ exchanges: [], waiting_for: names, is_own: true, stuck: null });

    expect(waiting([])).toBeUndefined();
    expect(waiting(['Scout', 'Rex'])).toBe('Waiting for Scout and Rex');
});
