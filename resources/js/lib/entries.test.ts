import { afterAll, beforeEach, describe, expect, test } from 'bun:test';

import { dropEntry, makeEntry, shareEntries } from '@/lib/entries';
import { guardTyping } from '@/lib/use-stay';

const before = ['window', 'location', 'document'].map(
    (name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const,
);

let entries: { path: string; state: { page?: string } | null }[];
let at: number;
let replaced: string[];
/** Whether the browser refuses another entry. */
let refuses: boolean;

const paths = () => entries.map(({ path }) => path);
const show = (path: string) => window.history.pushState({ page: path }, '', path);

function open(canTell: boolean): void {
    const history = {
        get state() {
            return entries[at]?.state;
        },
        pushState(state: null, _: string, path = entries[at]?.path ?? '') {
            if (refuses) {
                throw new DOMException('Too many', 'SecurityError');
            }

            entries = [...entries.slice(0, at + 1), { path, state }];
            at += 1;
        },
        replaceState(state: null, _: string, path = entries[at]?.path ?? '') {
            entries[at] = { path, state };
        },
        back() {
            setTimeout(() => {
                at -= 1;
                window.dispatchEvent(new Event('popstate'));
            });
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
        replace: (url: string) => replaced.push(url),
    };

    entries = [{ path: '/', state: null }];
    at = 0;
    replaced = [];
    refuses = false;
    Object.defineProperty(globalThis, 'document', { value: new EventTarget(), configurable: true });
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

    test('when it never comes, the entry goes again, and Inertia hears nothing of it', async () => {
        const heard: string[] = [];

        window.addEventListener('popstate', () => heard.push('popstate'));
        makeEntry();
        // Saved again meanwhile...
        window.history.replaceState({ page: '/' }, '', '/');
        dropEntry();
        await Bun.sleep(5);
        expect(at).toBe(0);
        expect(heard).toEqual([]);

        show('/nanos/2');
        expect(paths()).toEqual(['/', '/nanos/2']);

        // Nothing to take away once the page is there...
        dropEntry();
        await Bun.sleep(5);
        expect(at).toBe(1);
    });

    test('a whole page that loads after an update takes it too', () => {
        const load = (path: string) =>
            document.dispatchEvent(
                new CustomEvent('inertia:location', {
                    cancelable: true,
                    detail: { url: new URL(path, location.href) },
                }),
            );

        expect(load('/nanos/1')).toBe(true);
        makeEntry();
        expect(load('/')).toBe(true);
        expect(load('/nanos/1')).toBe(false);
        expect(replaced).toEqual(['http://nanocrew.test/nanos/1']);
    });

    test('a browser that refuses it breaks nothing', () => {
        refuses = true;
        makeEntry();
        refuses = false;
        show('/nanos/1');
        expect(paths()).toEqual(['/', '/nanos/1']);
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
