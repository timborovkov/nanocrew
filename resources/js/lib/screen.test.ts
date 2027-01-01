import { expect, spyOn, test } from 'bun:test';

import {
    countLoss,
    endingOf,
    fitsClipboard,
    givePageTime,
    hearWhy,
    pauseAfter,
    screenAddress,
    needsHands,
    wantsLogin,
    wantsToPay,
    wantsTakeover,
} from '@/lib/screen';
import type { Question } from '@/lib/types';

const asks = (tool: string) => ({ id: tool, tool, arguments: {} }) as Question;

test('a screen is on the same server as the page, over the same kind of connection', () => {
    expect(
        screenAddress(
            { nanoId: 7, screen: 'desktop', control: true, exposed: true },
            'https://nano.example/nanos/7?folder=a',
        ),
    ).toBe('wss://nano.example/nanos/7/screen?screen=desktop&control=true&exposed=true');
    expect(
        screenAddress(
            { nanoId: 7, screen: 'browser', control: false },
            'http://localhost:8000/nanos/7',
        ),
    ).toBe('ws://localhost:8000/nanos/7/screen?screen=browser&control=false&exposed=false');
    expect(
        screenAddress(
            { nanoId: 7, screen: 'desktop', subagentId: 12, control: false },
            'http://localhost:8000/nanos/7',
        ),
    ).toEndWith('?screen=desktop&control=false&exposed=false&subagent=12');
});

test('the page says why a screen went away', () => {
    expect(endingOf({ code: 4000, reason: 'The computer is asleep.' })).toEqual({
        paused: false,
        reason: 'The computer is asleep.',
    });
    expect(endingOf({ code: 4001, reason: '' }).paused).toBe(true);
    expect(endingOf({ code: 4002, reason: '' }).exposed).toBe(true);
    expect(endingOf({ code: 4003, reason: '' }).closed).toBe(true);
    expect(endingOf({ code: 1006, reason: '' }).reason).toBe('The connection was lost.');
});

test('only a connection that was lost is made again', () => {
    expect([1006, 4004].map((code) => endingOf({ code, reason: '' }).lost)).toEqual([true, true]);
    expect([1000, 4000, 4001, 4002, 4003].some((code) => endingOf({ code, reason: '' }).lost)).toBe(
        false,
    );
});

test('each connection that is lost soon makes the page wait longer', () => {
    let losses = 0;
    const pauses = Array.from({ length: 8 }, () => {
        losses = countLoss(losses, 500);

        return pauseAfter(losses) / 1000;
    });

    expect(pauses).toEqual([1, 2, 4, 8, 16, 32, 60, 60]);
    expect(pauseAfter(countLoss(losses, 90_000))).toBe(1000);
});

test('a screen takes no more text than its clipboard holds', () => {
    const most = 256 * 1024 - 1;

    expect(fitsClipboard('a'.repeat(most))).toBe(true);
    expect(fitsClipboard('a'.repeat(most + 1))).toBe(false);
    // Lines and letters can take up more there...
    expect(fitsClipboard('\n'.repeat(most / 2))).toBe(true);
    expect(fitsClipboard('\n'.repeat(most / 2 + 1))).toBe(false);
    expect(fitsClipboard('ü'.repeat(most / 2 + 1))).toBe(false);
});

test('only a step that asks for nothing else is a request to take over', () => {
    expect(wantsTakeover([asks('request_takeover')])).toBe(true);
    expect(wantsTakeover([asks('request_takeover'), asks('run_command')])).toBe(false);
    expect(wantsTakeover([])).toBe(false);
});

test('a login is asked for in a form only when nothing else waits with it', () => {
    expect(wantsLogin([asks('request_login')])).toBe(true);
    expect(wantsLogin([asks('request_login'), asks('request_login')])).toBe(false);
    expect(wantsLogin([asks('request_login'), asks('run_command')])).toBe(false);
    expect(needsHands([asks('request_login'), asks('request_takeover')])).toBe(true);
    expect(needsHands([asks('request_login'), asks('run_command')])).toBe(false);
    expect(needsHands([])).toBe(false);
    expect(wantsToPay([asks('pay')])).toBe(true);
    expect(wantsToPay([asks('pay'), asks('run_command')])).toBe(false);
    expect(wantsToPay([])).toBe(false);
});

test('a picture that changes all the time is drawn a bit in each frame', () => {
    const { document, requestAnimationFrame } = globalThis;
    const frames: (() => void)[] = [];
    let now = performance.now() + 1000;
    const clock = spyOn(performance, 'now').mockImplementation(() => now);
    const timer = spyOn(globalThis, 'setTimeout').mockImplementation(((run: () => void) =>
        run()) as unknown as typeof setTimeout);
    const socket = Object.assign(new EventTarget(), { onmessage: null }) as unknown as WebSocket;
    const drawn: unknown[] = [];
    const draw = () => frames.splice(0).forEach((frame) => frame());

    Object.assign(globalThis, {
        document: { hidden: false },
        requestAnimationFrame: (frame: () => void) => frames.push(frame),
    });

    try {
        givePageTime(socket);
        socket.onmessage = ({ data }) => {
            drawn.push(data);
            now += 4;
        };
        [1, 2, 3].forEach((data) => socket.dispatchEvent(new MessageEvent('message', { data })));
        expect(drawn).toEqual([]);

        draw();
        expect(drawn).toEqual([1, 2]);
        draw();
        expect(drawn).toEqual([1, 2, 3]);

        // Nothing is left to show once it's over...
        socket.dispatchEvent(new MessageEvent('message', { data: 4 }));
        socket.dispatchEvent(new Event('close'));
        draw();
        expect(drawn).toEqual([1, 2, 3]);
    } finally {
        Object.assign(globalThis, { document, requestAnimationFrame });
        clock.mockRestore();
        timer.mockRestore();
    }
});

test('why it ended is heard in full, and never drawn', () => {
    const socket = Object.assign(new EventTarget(), {
        onmessage: null,
    }) as unknown as WebSocket;
    const why = hearWhy(socket);
    const drawn: unknown[] = [];
    socket.addEventListener('message', ({ data }) => drawn.push(data));

    socket.dispatchEvent(new MessageEvent('message', { data: new ArrayBuffer(1) }));
    expect(why()).toBeUndefined();

    socket.dispatchEvent(new MessageEvent('message', { data: 'To get it, run: docker' }));
    expect(why()).toBe('To get it, run: docker');
    expect(drawn).toHaveLength(1);
});
