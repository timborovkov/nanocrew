import { afterAll, beforeEach, describe, expect, spyOn, test } from 'bun:test';

import { router } from '@inertiajs/react';

import { addTask } from '@/lib/new-tasks';
import { guardTyping, keepHere, stepsBetween } from '@/lib/use-stay';

const real = Object.getOwnPropertyDescriptor(globalThis, 'window');

/** Goes back and forward like a browser, but at once. */
class FakeHistory {
    entries: { url: string; state: unknown }[] = [{ url: '/chat', state: null }];
    at = 0;

    constructor(private readonly onMove: () => void) {}

    get state(): unknown {
        return this.entries[this.at]?.state;
    }

    get url(): string | undefined {
        return this.entries[this.at]?.url;
    }

    pushState(state: unknown, _: string, url: string): void {
        this.entries = [...this.entries.slice(0, this.at + 1), { url, state }];
        this.at += 1;
    }

    replaceState(state: unknown): void {
        this.entries[this.at] = { url: this.url ?? '', state };
    }

    go(steps: number): void {
        if (this.entries[this.at + steps]) {
            this.at += steps;
            this.onMove();
        }
    }
}

let browser: EventTarget;
let history: FakeHistory;
/** The pages that Inertia would have shown. */
let drawn: (string | undefined)[];

function open(canTell: boolean): void {
    browser = new EventTarget();
    history = new FakeHistory(() => browser.dispatchEvent(new Event('popstate')));
    drawn = [];

    const place = {
        get currentEntry() {
            return { index: history.at };
        },
    };

    Object.assign(browser, { history, ...(canTell && { navigation: place }) });
    Object.assign(globalThis, { window: browser });
    guardTyping();
    browser.addEventListener('popstate', () => drawn.push(history.url));

    // What Inertia does on the first page and on two more...
    history.replaceState({ page: 1 });
    history.pushState({ page: 2 }, '', '/tasks');
    history.pushState({ page: 3 }, '', '/tasks?task=1');
    history.pushState({ page: 4 }, '', '/settings');
    history.go(-1);
    drawn = [];
}

const asks = () => !browser.dispatchEvent(new Event('beforeunload', { cancelable: true }));

afterAll(() => {
    if (real) {
        Object.defineProperty(globalThis, 'window', real);
    } else {
        Reflect.deleteProperty(globalThis, 'window');
    }
});

describe.each([
    ['a browser that says where it is', true],
    ['one that does not', false],
])('in %s', (_, canTell) => {
    beforeEach(() => open(canTell));

    test.each([
        ['Back', -1, '/tasks'],
        ['Forward', 1, '/settings'],
        ['Back by two', -2, '/chat'],
    ])('%s asks first while someone types', (_name, steps, url) => {
        const goes: (() => void)[] = [];
        const stop = keepHere((go) => goes.push(go));

        // They stay, twice...
        history.go(steps);
        history.go(steps);
        expect(goes).toHaveLength(2);
        expect(history.url).toBe('/tasks?task=1');
        expect(drawn).toEqual([]);

        // And then they go after all...
        goes[1]?.();
        expect(history.url).toBe(url);
        expect(drawn).toEqual([url]);
        stop();
    });

    test('nothing asks once it is saved', () => {
        keepHere(() => expect.unreachable())();
        history.go(-1);
        expect(drawn).toEqual(['/tasks']);
        expect(asks()).toBe(false);
    });
});

test('leaving for good asks as long as either a text or a new task would be lost', async () => {
    let answer = () => {};

    open(true);
    spyOn(router, 'post').mockImplementation((_url, _body, visit) => {
        answer = () => {
            void visit?.onSuccess?.({ props: {} } as never);
            visit?.onFinish?.({} as never);
        };
    });
    const add = async () => {
        addTask('stay', 1, { key: 'a', title: 'Milk', status: 'todo' }, () => {});
        await Bun.sleep(1);
    };

    // The text is saved first...
    const stop = keepHere(() => {});
    expect(asks()).toBe(true);
    await add();
    stop();
    expect(asks()).toBe(true);
    answer();
    expect(asks()).toBe(false);

    // The task is...
    await add();
    const stopLater = keepHere(() => {});
    answer();
    expect(asks()).toBe(true);
    stopLater();
    expect(asks()).toBe(false);
});

test('whoever pressed Back or Forward is taken the other way', () => {
    expect(stepsBetween(2, 3)).toBe(1);
    expect(stepsBetween(5, 3)).toBe(-2);
    expect(stepsBetween(undefined, undefined)).toBe(1);
});
