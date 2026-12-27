import { expect, test } from 'bun:test';

import { CONNECTED, createLine } from '@/lib/feed-line';
import type { Heard, Source } from '@/lib/feed-line';

function fakeSource() {
    const listeners = new Map<string, (event: MessageEvent<string>) => void>();
    const source = {
        readyState: 0,
        close: () => {
            source.readyState = 2;
        },
        addEventListener: (type: string, listen: (event: MessageEvent<string>) => void) => {
            listeners.set(type, listen);
        },
        say: (type: string, data = '') => listeners.get(type)?.({ data } as MessageEvent<string>),
    };

    return source;
}

function setUp() {
    const sources: ReturnType<typeof fakeSource>[] = [];
    const line = createLine((): Source => {
        const source = fakeSource();
        sources.push(source);

        return source;
    }, 5);
    const listener = () => {
        const heard: Heard[] = [];

        return { heard, postMessage: (one: Heard) => void heard.push(one) };
    };

    return { sources, line, listener };
}

const pause = () => new Promise((resolve) => setTimeout(resolve, 20));

test('everyone shares one connection, and who joins later reads everything again', () => {
    const { sources, line, listener } = setUp();
    const [first, second] = [listener(), listener()];

    line.join(first);
    Object.assign(sources[0] ?? {}, { readyState: 1 });
    line.join(second);
    sources[0]?.say('feed', 'news');

    expect(sources).toHaveLength(1);
    expect(first.heard).toEqual([{ kind: 'event', data: 'news' }]);
    expect(second.heard).toEqual([CONNECTED, { kind: 'event', data: 'news' }]);
});

test('it closes with the last one and opens again for the next', () => {
    const { sources, line, listener } = setUp();
    const [first, second] = [listener(), listener()];

    line.join(first);
    line.join(second);
    line.leave(first);
    expect(sources[0]?.readyState).toBe(0);

    line.leave(second);
    expect(sources[0]?.readyState).toBe(2);

    line.join(first);
    expect(sources).toHaveLength(2);
});

test('it asks again after a refusal, but not once nobody listens', async () => {
    const { sources, line, listener } = setUp();
    const one = listener();

    line.join(one);
    Object.assign(sources[0] ?? {}, { readyState: 2 });
    sources[0]?.say('error');
    expect(one.heard).toEqual([{ kind: 'broke', refused: true }]);

    await pause();
    expect(sources).toHaveLength(2);

    Object.assign(sources[1] ?? {}, { readyState: 2 });
    sources[1]?.say('error');
    line.leave(one);
    await pause();
    expect(sources).toHaveLength(2);
});

test('someone who comes after a refusal does not have to wait', () => {
    const { sources, line, listener } = setUp();

    line.join(listener());
    Object.assign(sources[0] ?? {}, { readyState: 2 });
    sources[0]?.say('error');
    line.join(listener());

    expect(sources).toHaveLength(2);
});
