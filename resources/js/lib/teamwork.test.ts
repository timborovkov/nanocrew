import { expect, test } from 'bun:test';

import { approvalNote, exchangeIn, waitingText } from '@/lib/teamwork';
import type { Entry, Exchange, ToolUse } from '@/lib/types';

const exchange: Exchange = {
    id: 5,
    asker_id: 1,
    asker_name: 'Pip',
    asked_id: 2,
    asked_name: 'Scout',
    status: 'open',
    request: 'Where is it?',
    answer: null,
    awaits_answer: true,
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

test('each side of an exchange names the other nano', () => {
    const part = (entry: Entry, change = {}) => exchangeIn(entry, [{ ...exchange, ...change }]);
    const call: Entry = { kind: 'used', ...use('ask_nano', { exchange: 5 }) };

    const told: Entry = { kind: 'used', ...use('tell_nano', { exchange: 5 }) };

    // Nothing comes back from one that was only told...
    expect(part(told, { awaits_answer: false })?.status).toBe('done');
    expect(part(told, { awaits_answer: false, status: 'failed' })?.status).toBe('failed');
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
