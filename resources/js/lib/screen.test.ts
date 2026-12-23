import { expect, test } from 'bun:test';

import { endingOf, screenAddress, wantsTakeover } from '@/lib/screen';
import type { Question } from '@/lib/types';

const asks = (tool: string) => ({ id: tool, tool, arguments: {} }) as Question;

test('a screen is on the same server as the page, over the same kind of connection', () => {
    expect(
        screenAddress(
            { nanoId: 7, control: true, exposed: true },
            'https://nano.example/nanos/7?folder=a',
        ),
    ).toBe('wss://nano.example/nanos/7/screen?control=true&exposed=true');
    expect(screenAddress({ nanoId: 7, control: false }, 'http://localhost:8000/nanos/7')).toBe(
        'ws://localhost:8000/nanos/7/screen?control=false&exposed=false',
    );
});

test('the page says why a screen went away', () => {
    expect(endingOf({ code: 4000, reason: 'The computer is asleep.' })).toEqual({
        paused: false,
        reason: 'The computer is asleep.',
    });
    expect(endingOf({ code: 4001, reason: '' }).paused).toBe(true);
    expect(endingOf({ code: 4002, reason: '' }).exposed).toBe(true);
    expect(endingOf({ code: 1006, reason: '' }).reason).toBe('The connection was lost.');
});

test('only a step that asks for nothing else is a request to take over', () => {
    expect(wantsTakeover([asks('request_takeover')])).toBe(true);
    expect(wantsTakeover([asks('request_takeover'), asks('run_command')])).toBe(false);
    expect(wantsTakeover([])).toBe(false);
});
