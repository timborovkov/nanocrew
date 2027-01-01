import { afterEach, beforeEach, expect, jest, test } from 'bun:test';

import { connectLine } from '@/lib/terminal-line';

/** The server's end of each connection, in the order they were made. */
let made: FakeSocket[] = [];

class FakeSocket extends EventTarget {
    static readonly OPEN = 1;
    readyState = 0;
    sent: (string | Uint8Array)[] = [];
    closedWith: number | undefined;

    constructor(readonly address: string) {
        super();
        made.push(this);
    }

    send(what: string | Uint8Array) {
        this.sent.push(what);
    }

    close(code = 1005) {
        this.closedWith = code;
    }

    open() {
        this.readyState = 1;
        this.dispatchEvent(new Event('open'));
    }

    says(text: string) {
        this.dispatchEvent(
            new MessageEvent('message', { data: new TextEncoder().encode(text).buffer }),
        );
    }

    answers() {
        this.dispatchEvent(new MessageEvent('message', { data: 'here' }));
    }

    drops(code: number) {
        this.readyState = 3;
        this.dispatchEvent(Object.assign(new Event('close'), { code, reason: '' }));
    }
}

const real = globalThis.WebSocket;

beforeEach(() => {
    made = [];
    jest.useFakeTimers();
    Object.assign(globalThis, { WebSocket: FakeSocket });
});

afterEach(() => {
    jest.useRealTimers();
    Object.assign(globalThis, { WebSocket: real });
});

function page() {
    const heard: string[] = [];
    const draws: (() => void)[] = [];
    let look = () => {};
    const line = connectLine({
        address: ({ had }) => (had ? `got ${had.got}, drew ${had.drawn}` : 'new'),
        onOpen: () => heard.push('open'),
        onConnect: () => line.tell({ resize: [80, 24] }),
        onSaid: (said, drew) => {
            heard.push(new TextDecoder().decode(said));
            draws.push(drew);
        },
        onAway: (isAway) => heard.push(isAway ? 'away' : 'back'),
        onEnd: ({ code, reason }, wasOpen) =>
            heard.push(`end ${code} ${wasOpen}${reason && ` ${reason}`}`),
        hints: (hinted) => {
            look = hinted;

            return () => {
                look = () => {};
            };
        },
    });

    return { line, heard, draws, look: () => look() };
}

/** One that's open and has said `$ `. */
function opened() {
    const there = page();
    made[0]?.open();
    made[0]?.says('$ ');

    return there;
}

const typed = new TextEncoder().encode('ls');

test('a lost connection is made again, and says what the page has', () => {
    const { line, heard, draws } = opened();
    draws[0]?.();
    made[0]?.says('abc');
    made[0]?.drops(1006);
    line.type(typed);
    expect(heard).toEqual(['open', '$ ', 'abc', 'away']);

    jest.advanceTimersByTime(500);
    expect(made[1]?.address).toBe('got 5, drew 2');

    // Drawn since the address was made, so the server hears of it now...
    draws[1]?.();
    made[1]?.open();
    expect(made[1]?.sent).toEqual(['{"resize":[80,24]}', '{"read":3}', '"asks"']);
    line.type(typed);
    made[1]?.answers();
    line.type(typed);

    expect(heard.at(-1)).toBe('back');
    expect(
        made.flatMap(({ sent }) => sent).filter((what) => typeof what !== 'string'),
    ).toHaveLength(1);
});

test('a connection that nothing comes from any more is given up', () => {
    const { heard } = opened();
    jest.advanceTimersByTime(20_000);
    expect(made[0]?.sent.at(-1)).toBe('"asks"');
    made[0]?.answers();

    jest.advanceTimersByTime(20_000);
    jest.advanceTimersByTime(10_000);
    // The server knows by this that the page comes back...
    expect(made[0]?.closedWith).toBe(4010);
    expect(heard.at(-1)).toBe('away');

    // What still comes from it is too late...
    made[0]?.says('late');
    expect(heard.at(-1)).toBe('away');
});

test('a page that someone looks at again does not wait for the next try', () => {
    const { look } = opened();
    look();
    expect(made[0]?.sent.at(-1)).toBe('"asks"');

    made[0]?.drops(1006);
    look();
    expect(made).toHaveLength(2);
    jest.advanceTimersByTime(5000);
    expect(made).toHaveLength(2);
});

test('it waits longer after each try, and gives up in the end', () => {
    const { heard, look } = opened();
    made[0]?.drops(1006);

    for (let second = 0; second < 11 * 60; second += 1) {
        jest.advanceTimersByTime(1000);
        const last = made.at(-1);

        if (last?.readyState === 0) {
            last.drops(1006);
        }
    }

    expect(heard.at(-1)).toBe('end 1006 true');
    expect(made.length).toBeLessThan(100);
    const all = made.length;
    look();
    expect(made).toHaveLength(all);
});

test('what the server ends is over, and so is what never opened', () => {
    for (const code of [1000, 4001, 4004]) {
        made = [];
        const { heard } = opened();
        made[0]?.drops(code);
        jest.advanceTimersByTime(60_000);
        expect(heard.at(-1)).toBe(`end ${code} true`);
        expect(made).toHaveLength(1);
    }

    made = [];
    const { heard } = page();
    made[0]?.drops(1006);
    expect(heard).toEqual(['end 1006 false']);
});

test('why it ended is heard in full before the connection closes', () => {
    const { heard } = page();
    made[0]?.dispatchEvent(new MessageEvent('message', { data: 'To get it, run: docker' }));
    made[0]?.drops(4000);
    expect(heard).toEqual(['end 4000 false To get it, run: docker']);
});

test('closing it ends the terminal, and nothing connects again', () => {
    const { line, heard, look } = opened();
    line.close();
    expect(made[0]?.closedWith).toBe(1005);
    look();
    jest.advanceTimersByTime(60_000);
    expect(made).toHaveLength(1);
    expect(heard).toEqual(['open', '$ ']);
});

test('a large paste is not taken for a connection that nothing comes from', () => {
    const { line, heard } = opened();
    const before = made[0]?.sent.length ?? 0;
    line.type(new Uint8Array(40_000));

    // The server answers after each piece, however slowly they get there...
    const sent = made[0]?.sent.slice(before) ?? [];
    expect(sent.map((what) => (typeof what === 'string' ? what : what.length))).toEqual([
        16_384,
        '"asks"',
        16_384,
        '"asks"',
        7232,
        '"asks"',
    ]);

    jest.advanceTimersByTime(20_000);

    for (let second = 0; second < 24; second += 8) {
        jest.advanceTimersByTime(8000);
        made[0]?.answers();
    }

    expect(heard).toEqual(['open', '$ ']);
});
