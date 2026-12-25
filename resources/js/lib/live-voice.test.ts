import { afterEach, beforeEach, expect, test } from 'bun:test';

import { openTalk, talkAddress } from '@/lib/live-voice';
import type { LiveTalk } from '@/lib/live-voice';
import type { Microphone } from '@/lib/recorder';

class FakeSocket extends EventTarget {
    static OPEN = 1;
    static latest: FakeSocket;
    readyState = 1;
    sent: unknown[] = [];

    constructor(readonly url: string) {
        super();
        FakeSocket.latest = this;
    }

    send(data: unknown) {
        this.sent.push(typeof data === 'string' ? JSON.parse(data) : data);
    }

    close() {
        this.readyState = 3;
        this.dispatchEvent(new Event('close'));
    }

    gives(data: object | ArrayBuffer) {
        this.dispatchEvent(
            Object.assign(new Event('message'), {
                data: data instanceof ArrayBuffer ? data : JSON.stringify(data),
            }),
        );
    }
}

const before = { WebSocket: globalThis.WebSocket, location: globalThis.location };
let happened: unknown[];
let talk: LiveTalk;
let rest: number;

beforeEach(() => {
    happened = [];
    rest = 0;
    Object.assign(globalThis, {
        WebSocket: FakeSocket,
        location: { href: 'https://crew.test/nanos/1' },
    });
    talk = openTalk(
        {
            chat: '/nanos/1',
            told: 'live/1/grok',
            microphone: { stream: {} } as Microphone,
            speaker: {
                begin: (item) => happened.push(`begin ${item}`),
                add: (sound) => happened.push(sound.byteLength),
                hush: () => [{ item: 'a', ms: 300 }],
                remaining: () => rest,
                close: () => undefined,
            },
        },
        {
            onReady: () => happened.push('ready'),
            onInterrupted: () => happened.push('interrupted'),
            onLine: ({ text }) => happened.push(text),
            onEnd: (problem) => happened.push(problem ?? 'end'),
        },
    );
});

afterEach(() => {
    talk.close();
    Object.assign(globalThis, before);
});

test('the address says what they were told', () => {
    expect(talkAddress('/nanos/1', undefined, 'http://localhost/x?y=1')).toBe(
        'ws://localhost/nanos/1/talk',
    );
    expect(FakeSocket.latest.url).toBe('wss://crew.test/nanos/1/talk?told=live%2F1%2Fgrok');
});

test('what comes in is played, and speaking stops it', () => {
    const socket = FakeSocket.latest;

    socket.gives({ type: 'item', id: 'a' });
    socket.gives(new ArrayBuffer(4));
    socket.gives({ type: 'line', by_nano: true, text: 'Hello' });
    socket.gives({ type: 'hush' });

    expect(happened).toEqual(['begin a', 4, 'Hello', 'interrupted']);
    expect(socket.sent).toEqual([{ type: 'played', item: 'a', ms: 300 }]);

    talk.interrupt();
    expect(socket.sent.at(-1)).toEqual({ type: 'enough' });
});

test('its last words are heard before it ends', async () => {
    rest = 40;
    FakeSocket.latest.gives({ type: 'end', problem: null });
    FakeSocket.latest.close();
    expect(happened).toEqual([]);

    await Bun.sleep(80);
    expect(happened).toEqual(['end']);
});

test('one they closed says nothing', () => {
    talk.close();
    expect(happened).toEqual([]);
});

test('a lost connection ends it', () => {
    FakeSocket.latest.close();
    expect(happened).toHaveLength(1);
    expect(happened[0]).toContain('connection was lost');
});
