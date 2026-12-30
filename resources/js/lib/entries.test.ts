import { afterAll, beforeEach, describe, expect, test } from 'bun:test';

import { makeEntry, shareEntries } from '@/lib/entries';
import { guardTyping } from '@/lib/use-stay';

const before = ['window', 'location'].map(
    (name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const,
);

let entries: { path: string; state: { page?: string } | null }[];
let at: number;

const paths = () => entries.map(({ path }) => path);
const show = (path: string) => window.history.pushState({ page: path }, '', path);

function open(canTell: boolean): void {
    const history = {
        get state() {
            return entries[at]?.state;
        },
        pushState(state: null, _: string, path = entries[at]?.path ?? '') {
            entries = [...entries.slice(0, at + 1), { path, state }];
            at += 1;
        },
        replaceState(state: null, _: string, path = entries[at]?.path ?? '') {
            entries[at] = { path, state };
        },
    };
    const navigation = {
        get currentEntry() {
            return { index: at };
        },
    };
    const place = {
        get pathname() {
            return entries[at]?.path;
        },
        get href() {
            return `http://nanocrew.test${entries[at]?.path}`;
        },
    };

    entries = [{ path: '/', state: null }];
    at = 0;
    Object.defineProperty(globalThis, 'location', { value: place, configurable: true });
    Object.defineProperty(globalThis, 'window', {
        value: Object.assign(new EventTarget(), { history, ...(canTell && { navigation }) }),
        configurable: true,
    });
    guardTyping();
    shareEntries();
    window.history.replaceState({ page: '/' }, '', '/');
}

afterAll(() => {
    for (const [name, was] of before) {
        if (was) {
            Object.defineProperty(globalThis, name, was);
        } else {
            Reflect.deleteProperty(globalThis, name);
        }
    }
});

describe.each([
    ['a browser that says where it is', true],
    ['one that does not', false],
])('in %s', (_, canTell) => {
    beforeEach(() => open(canTell));

    test('the next page takes the entry that was made for it', () => {
        makeEntry();
        expect(paths()).toEqual(['/', '/']);
        expect(entries[1]?.state?.page).toBe('/');

        show('/nanos/1');
        expect(paths()).toEqual(['/', '/nanos/1']);

        // And only that one...
        show('/nanos/2');
        expect(paths()).toEqual(['/', '/nanos/1', '/nanos/2']);
    });

    test('when it never comes, the one after gets the entry', () => {
        makeEntry();
        // Saved again meanwhile...
        window.history.replaceState({ page: '/' }, '', '/');
        makeEntry();
        show('/nanos/2');
        expect(paths()).toEqual(['/', '/nanos/2']);
    });

    test('whoever went back before it came gets a new one', () => {
        makeEntry();
        at = 0;
        show('/nanos/1');
        expect(paths()).toEqual(['/', '/nanos/1']);
        show('/nanos/2');
        expect(paths()).toEqual(['/', '/nanos/1', '/nanos/2']);
    });

    test('a page that replaced it keeps it', () => {
        makeEntry();
        window.history.replaceState({ page: '/tasks' }, '', '/tasks');
        show('/nanos/1');
        expect(paths()).toEqual(['/', '/tasks', '/nanos/1']);
    });
});
