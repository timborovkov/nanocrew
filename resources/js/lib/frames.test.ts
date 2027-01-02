import { describe, expect, test } from 'bun:test';

import { fakeBrowser } from '@/lib/browser.fake';
import type { ArtifactData, Save } from '@/lib/artifact-data';
import type { Offer } from '@/lib/artifact-messages';
import type * as frames from '@/lib/frames';
import type { Problem } from '@/lib/artifact-problems';
import { readFrame, SANDBOX } from '@/lib/frames';

const here = 'https://nanocrew.test';
const link = (address: unknown) => readFrame({ link: address }, here);

test('HTML never gets the origin of the app', () => {
    expect(SANDBOX).not.toMatch(/same-origin|top-navigation|popups|downloads/);
});

describe('what a frame says', () => {
    test('is that it is ready, or which link someone pressed', () => {
        expect(readFrame({ ready: true }, here)).toEqual({ kind: 'ready' });
        expect(link('https://a.test/b?c#d')).toEqual({
            kind: 'link',
            address: 'https://a.test/b?c#d',
        });
        expect(link('mailto:a@b.test')).toEqual({ kind: 'link', address: 'mailto:a@b.test' });
    });

    test('is nothing if it could do more than open a page', () => {
        for (const address of [
            'javascript:alert(1)',
            'data:text/html,a',
            'blob:https://a.test/1',
            `${here}/p/other.html`,
            '/settings',
            `https://a.test/${'a'.repeat(2000)}`,
            1,
        ]) {
            expect(link(address)).toBeUndefined();
        }

        for (const said of [null, 'ready', 1, {}, { source: 'a' }]) {
            expect(readFrame(said, here)).toBeUndefined();
        }
    });

    test('can be something to save, if it has the right shape', () => {
        const save: Save = { id: 1, scope: 'shared', key: 'votes', value: '1', version: 0 };
        expect(readFrame({ save: { ...save, page: 7 } }, here)).toEqual({ kind: 'save', save });
        expect(
            readFrame({ save: { ...save, scope: 'mine', value: null, version: undefined } }, here),
        ).toMatchObject({ save: { scope: 'mine', value: null } });

        for (const wrong of [
            { id: '1' },
            { scope: 'ben' },
            { key: 1 },
            { key: 'a'.repeat(201) },
            { value: { a: 1 } },
            { value: 'a'.repeat(64 * 1024 + 1) },
            { version: -1 },
            { version: '1' },
        ]) {
            expect(readFrame({ save: { ...save, ...wrong } }, here)).toBeUndefined();
        }

        expect(readFrame({ save: 'all' }, here)).toBeUndefined();
        expect(readFrame({ save: { ...save, key: '🍵'.slice(0, 1) } }, here)).toBeUndefined();
        expect(readFrame({ save: { ...save, isKept: true } }, here)).toMatchObject({
            save: { isKept: true },
        });
    });

    test('can be what went wrong, in few words', () => {
        const problem = { kind: 'script', says: 'TypeError: a is not a function' };
        const read = (more: object) => readFrame({ problem: { ...problem, ...more } }, here);
        expect(read({ page: 7, line: 3 })).toEqual({ kind: 'problem', problem } as never);

        expect(read({ says: 'a'.repeat(5000) })).toMatchObject({
            problem: { says: 'a'.repeat(300) },
        });

        for (const wrong of [{ kind: 'other' }, { says: '  ' }, { says: { a: 1 } }]) {
            expect(read(wrong)).toBeUndefined();
        }

        expect(readFrame({ problem: 'all' }, here)).toBeUndefined();
    });

    test('can be a message for someone to send, and nothing it says can send it', () => {
        const offer = { id: 1, text: 'Plan my week' };
        expect(readFrame({ offer: { ...offer, isSent: true, page: 7 } }, here)).toEqual({
            kind: 'offer',
            offer,
        });
        expect(readFrame({ offer: 'Plan my week' }, here)).toBeUndefined();
    });
});

test('HTML that may have frozen the tab waits, and any other runs', async () => {
    const browser = fakeBrowser();
    // The tab is as it was left, so this is a new page in it...
    const load = async (visit: number) =>
        (await import(`@/lib/frames?visit=${visit}`)) as typeof frames;

    try {
        Object.assign(browser.document, { visibilityState: 'visible' });

        const first = await load(1);
        expect(first.mayHaveFrozen('/pages/1/')).toBe(false);
        first.whileRunning('/pages/1/');

        // It never got to say that it went away...
        const second = await load(2);
        expect(second.mayHaveFrozen('/pages/1/')).toBe(true);
        expect(second.mayHaveFrozen('/pages/2/')).toBe(false);

        const stop = second.whileRunning('/pages/1/');
        expect(second.mayHaveFrozen('/pages/1/')).toBe(false);
        stop();
        expect((await load(3)).mayHaveFrozen('/pages/1/')).toBe(false);

        second.whileRunning('/pages/1/');
        browser.window.dispatchEvent(new Event('pagehide'));
        expect((await load(4)).mayHaveFrozen('/pages/1/')).toBe(false);
    } finally {
        browser.close();
    }
});

/** The script of the real frame, in a page where time only passes when a test says so. */
async function openFrame(given: object = {}) {
    const file = new URL('../../../src/http/handlers/page_frames.rs', import.meta.url);
    const [, script = ''] = /<script>([^]*?)<\/script>/.exec(await Bun.file(file).text()) ?? [];
    const said: { save?: Save; problem?: Problem; offer?: Offer }[] = [];
    const app = { postMessage: (message: (typeof said)[number]) => said.push(message) };
    const heard = new Map<string, ((event: object) => void)[]>();
    const hear = (type: string, run: (event: object) => void) =>
        heard.set(type, [...(heard.get(type) ?? []), run]);
    const fire = (type: string, event: object) => heard.get(type)?.forEach((run) => run(event));
    const logged: unknown[][] = [];
    /** What the artifact has in it that loads something, by its address. */
    const elements: string[] = [];
    const later: { at: number; run: (time: number) => void }[] = [];
    let now = 0;
    let isInside = false;
    let slowness = 0;
    const moving = {
        playState: 'running',
        pause: () => void (moving.playState = 'paused'),
        play: () => void (moving.playState = 'running'),
    };
    const window: Record<string, unknown> = {
        parent: app,
        requestAnimationFrame: (run: (time: number) => void) => later.push({ at: now + 16, run }),
    };
    const page = {
        window,
        document: {
            open: () => undefined,
            write: () => undefined,
            close: () => undefined,
            hasFocus: () => isInside,
            getAnimations: () => [moving],
            fonts: { addEventListener: hear },
            baseURI: 'https://nanocrew.test/p/frame',
            querySelectorAll: () => elements.map((address) => ({ getAttribute: () => address })),
        },
        location: new URL('https://nanocrew.test/p/frame'),
        console: { error: (...given: unknown[]) => logged.push(given) },
        addEventListener: hear,
        performance: { now: () => now },
        setTimeout: (run: () => void, wait: number) => later.push({ at: now + wait, run }),
        requestAnimationFrame: window.requestAnimationFrame,
    };
    const pass = (until: number) => {
        while (now < until) {
            const [next] = later.sort((one, other) => one.at - other.at);

            if (!next || next.at > until) {
                break;
            }

            later.shift();
            now = Math.max(now, next.at) + slowness;
            next.run(now);
        }

        now = Math.max(now, until);
    };
    const tell = (data: object) => fire('message', { source: app, data });

    // eslint-disable-next-line no-implied-eval
    const start = new Function(...Object.keys(page), script) as (...parts: unknown[]) => void;
    start(...Object.values(page));
    tell({ source: '<p>Costs</p>', ...given });

    return {
        window,
        tell,
        fire,
        elements,
        logged,
        console: page.console,
        /** What it said went wrong since the last time. */
        problems: () => said.splice(0).flatMap(({ problem }) => problem ?? []),
        /** What it asked to have sent since the last time. */
        offers: () => said.splice(0).flatMap(({ offer }) => offer ?? []),
        /** What it asked to be saved since the last time. */
        asked: () => said.splice(0).flatMap(({ save }) => save ?? []),
        type: () => tell({ typing: true }),
        press: () => {
            isInside = true;
        },
        /** Whether what CSS moves still does after that time, if drawing a frame takes this much longer. */
        moves: (cost: number, during: number) => {
            slowness = cost;
            pass(now + during);
            slowness = 0;

            return moving.playState === 'running';
        },
        /** How often an animation draws in that time, if each takes this long. */
        draws: (cost: number, during: number) => {
            const ask = window.requestAnimationFrame as (run: () => void) => number;
            const until = now + during;
            let count = 0;
            let id: number;
            const draw = () => {
                count += 1;
                now += cost;
                id = ask(draw);
            };

            id = ask(draw);

            pass(until);
            (window.cancelAnimationFrame as (id: number) => void)(id);

            return count;
        },
    };
}

describe('an animation in a frame', () => {
    test('runs as ever if it takes no time, also while someone types', async () => {
        const frame = await openFrame();
        expect(frame.draws(1, 1000)).toBeGreaterThan(55);
        frame.type();
        expect(frame.draws(1, 1000)).toBeGreaterThan(55);
    });

    test('leaves time for the page around it if it takes long, unless they are busy in it', async () => {
        const watched = await openFrame();
        const used = await openFrame();
        used.press();

        expect(watched.draws(80, 4000)).toBeLessThan(23);
        expect(used.draws(80, 4000)).toBeGreaterThan(35);
    });

    test('holds still while someone types, if it takes long', async () => {
        const frame = await openFrame();
        frame.draws(80, 1000);
        frame.type();
        expect(frame.draws(80, 300)).toBe(0);
        expect(frame.draws(80, 1000)).toBeGreaterThan(3);
    });
    test('stops for someone who types if CSS moves it and that takes long', async () => {
        const light = await openFrame();
        light.type();
        expect(light.moves(0, 200)).toBe(true);

        const heavy = await openFrame();
        heavy.type();
        expect(heavy.moves(80, 300)).toBe(false);
        heavy.type();
        expect(heavy.moves(80, 300)).toBe(false);
        expect(heavy.moves(80, 1000)).toBe(true);
    });
});

describe('what goes wrong in a frame', () => {
    const at = 'https://nanocrew.test/p/frame';

    test('is said once each', async () => {
        const { window, fire, problems, ...frame } = await openFrame();
        const error = { target: window, message: 'TypeError: a is not a function' };
        fire('error', error);
        fire('error', { ...error, lineno: 9 });
        fire('error', {
            target: window,
            message:
                "Uncaught SyntaxError: Failed to execute 'write' on 'Document': Unexpected token ';'",
        });
        fire('unhandledrejection', { reason: new RangeError('too far') });
        frame.console.error('Couldn’t draw', 7, new Error('no data'));

        expect(problems()).toEqual([
            { kind: 'script', says: 'TypeError: a is not a function' },
            { kind: 'script', says: "Uncaught SyntaxError: Unexpected token ';'" },
            { kind: 'promise', says: 'RangeError: too far' },
            { kind: 'console', says: 'Couldn’t draw 7 Error: no data' },
        ]);
        expect(frame.logged).toHaveLength(1);
    });

    test('says nothing of what an object holds, and nothing that is no problem', async () => {
        const { window, fire, problems, ...frame } = await openFrame();
        frame.console.error('Refused', { password: 'hunter2' }, ['hunter2']);
        fire('unhandledrejection', { reason: { toString: () => 'hunter2' } });
        fire('error', { target: window, message: 'ResizeObserver loop limit exceeded' });

        expect(problems().map(({ says }) => says)).toEqual([
            'Refused (an object) (an object)',
            '(an object)',
        ]);
    });

    test('can be something that did not load, as the code has it', async () => {
        const { fire, problems, elements } = await openFrame();
        const lost = (localName: string, address: string | null) =>
            fire('error', { target: { localName, getAttribute: () => address } });
        lost('img', '/logo.png');
        lost('img', 'data:image/png;base64,AAAA');
        lost('script', 'https://cdn.jsdelivr.net/npm/nothing.js');
        lost('video', '/film.mp4');
        fire('loadingerror', { fontfaces: [{ family: 'Inter' }] });

        // The element says so itself, and what a style asks for has none...
        elements.push('/logo.png');
        const blocked = { effectiveDirective: 'img-src' };
        fire('securitypolicyviolation', { ...blocked, blockedURI: `${new URL('/logo.png', at)}` });
        fire('securitypolicyviolation', { ...blocked, blockedURI: `${new URL('/back.png', at)}` });
        fire('securitypolicyviolation', { ...blocked, blockedURI: 'https://a.test/back.png' });

        expect(problems().map(({ says }) => says)).toEqual([
            'Picture: /logo.png',
            'Picture: one from the code itself',
            'Script: https://cdn.jsdelivr.net/npm/nothing.js',
            'Font: Inter',
            'Picture: /back.png',
            'Picture: https://a.test/back.png',
        ]);
    });

    test('is no more than 20, each of them short', async () => {
        const { problems, ...frame } = await openFrame();
        Array.from({ length: 50 }, (_, index) => frame.console.error(index, 'a'.repeat(5000)));
        const said = problems();
        expect(said).toHaveLength(20);
        expect(said.every(({ says }) => says.length === 300)).toBe(true);
    });
});

interface Part {
    get: (key: string) => unknown;
    all: () => Record<string, unknown>;
    set: (key: string, value: unknown) => Promise<void>;
    remove: (key: string) => Promise<void>;
    update: (key: string, change: (old: unknown) => unknown) => Promise<void>;
    onChange: (listener: (keys: string[]) => void) => () => void;
}

type Entries = Record<string, [value: unknown, version: number]>;

function dataOf(asOf: number, shared: Entries, mine: Entries = {}): ArtifactData {
    const saved = (entries: Entries) =>
        Object.fromEntries(
            Object.entries(entries).map(([key, [value, version]]) => [
                key,
                { value: JSON.stringify(value), version },
            ]),
        );

    return { page: 1, shared: saved(shared), mine: saved(mine), as_of: asOf };
}

/** A frame whose artifact remembers this. */
async function openMemory(data?: ArtifactData, canSave = data !== undefined) {
    const frame = await openFrame({ data, canSave });
    const { nanocrew, localStorage } = frame.window as {
        nanocrew: { shared: Part; mine: Part; canSave: boolean };
        localStorage: Storage;
    };
    const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

    return {
        ...frame,
        nanocrew,
        ...nanocrew,
        localStorage,
        settle,
        answer: async (answer: object) => {
            frame.tell(answer);
            await settle();
        },
    };
}

test('an artifact knows who looks at it, and only that', async () => {
    type Window = { nanocrew: { me: unknown } };
    const mia = { name: 'Mia', role: 'participant', id: 7 };
    const frame = await openFrame({ me: mia });
    const { nanocrew } = frame.window as unknown as Window;
    expect(nanocrew.me).toEqual({ name: 'Mia', role: 'participant' });

    frame.tell({ me: { name: 'Mia', role: 'viewer' } });
    expect(nanocrew.me).toEqual({ name: 'Mia', role: 'viewer' });

    // With a public link, nobody is known...
    const open = await openFrame();
    expect((open.window as unknown as Window).nanocrew.me).toBeNull();
});

/** What a promise was refused with, by name. */
const refusal = (promise: Promise<unknown>) =>
    promise.then(
        () => 'saved',
        (error: Error) => error.name,
    );

describe('what an artifact remembers', () => {
    test('is there at once, and shows before it is saved', async () => {
        const { shared, asked, answer, nanocrew } = await openMemory(
            dataOf(1, { votes: [{ tea: 1 }, 5] }),
        );
        expect(nanocrew.canSave).toBe(true);
        expect(shared.all()).toEqual({ votes: { tea: 1 } });
        // What it does with a value changes nothing by itself...
        (shared.get('votes') as { tea: number }).tea = 9;

        const saving = shared.set('votes', { tea: 2 });
        expect(shared.get('votes')).toEqual({ tea: 2 });
        const [save] = asked();
        expect(save).toEqual({
            id: 1,
            scope: 'shared',
            key: 'votes',
            value: '{"tea":2}',
            version: 5,
        });

        await answer({ saved: 1, version: 6, data: dataOf(2, { votes: [{ tea: 2 }, 6] }) });
        expect(await refusal(saving)).toBe('saved');
        expect(shared.get('votes')).toEqual({ tea: 2 });
    });

    test('goes on from its own last change, and only saves the newest', async () => {
        const { shared, asked, answer } = await openMemory(dataOf(1, {}));
        const all = ['a', 'b', 'c'].map((text) => shared.set('note', text));
        expect(asked()).toMatchObject([{ value: '"a"', version: 0 }]);

        await answer({ saved: 1, version: 7, data: dataOf(2, { note: ['a', 7] }) });
        expect(shared.get('note')).toBe('c');
        expect(asked()).toMatchObject([{ value: '"c"', version: 7 }]);

        await answer({ saved: 2, version: 8, data: dataOf(3, { note: ['c', 8] }) });
        expect(await Promise.all(all.map(refusal))).toEqual(['saved', 'saved', 'saved']);
    });

    test('goes back to what someone else saved first, and says so', async () => {
        const { shared, asked, answer } = await openMemory(dataOf(1, { note: ['old', 1] }));
        const heard: string[][] = [];
        shared.onChange((keys) => heard.push(keys));
        const refused = [shared.set('note', 'mine'), shared.set('note', 'later')].map(refusal);

        await answer({ refused: 1, reason: 'Conflict', data: dataOf(2, { note: ['theirs', 2] }) });
        expect(await Promise.all(refused)).toEqual(['Conflict', 'Conflict']);
        expect(shared.get('note')).toBe('theirs');
        expect(heard).toEqual([['note']]);
        expect(asked()).toHaveLength(1);
    });

    test('starts an update again when someone else was first', async () => {
        const { shared, asked, answer, settle } = await openMemory(dataOf(1, { votes: [1, 1] }));
        const adding = shared.update('votes', (old) => Number(old) + 1);
        await settle();
        expect(asked()).toMatchObject([{ value: '2', version: 1 }]);

        await answer({ refused: 1, reason: 'Conflict', data: dataOf(2, { votes: [5, 2] }) });
        expect(asked()).toMatchObject([{ value: '6', version: 2 }]);
        await answer({ saved: 2, version: 3, data: dataOf(3, { votes: [6, 3] }) });
        expect(await refusal(adding)).toBe('saved');

        // Those that wait go together, each after the one before...
        const more = [1, 2, 3].map((n) => shared.update('votes', (old) => Number(old) + n));
        const wrong = refusal(
            shared.update('votes', () => {
                throw new RangeError();
            }),
        );
        await settle();
        expect(asked()).toMatchObject([{ value: '7', version: 3 }]);
        await answer({ saved: 3, version: 4, data: dataOf(4, { votes: [7, 4] }) });
        expect(asked()).toMatchObject([{ value: '12', version: 4 }]);
        await answer({ saved: 4, version: 5, data: dataOf(5, { votes: [12, 5] }) });
        expect(await Promise.all(more.map(refusal))).toEqual(['saved', 'saved', 'saved']);
        expect(await wrong).toBe('RangeError');

        // One that gives nothing back is a mistake, and deletes nothing...
        expect(await refusal(shared.update('votes', () => undefined))).toBe('TypeError');
        expect(shared.get('votes')).toBe(12);
    });

    test('changes when someone else saves, and never back to an older answer', async () => {
        const { shared, answer } = await openMemory(dataOf(5, { a: [1, 1], b: [1, 1] }));
        const heard: string[][] = [];
        const stop = shared.onChange((keys) => heard.push(keys));

        await answer({ data: dataOf(7, { a: [2, 2], c: [1, 1] }) });
        await answer({ data: dataOf(6, { a: [1, 1] }) });
        expect(shared.all()).toEqual({ a: 2, c: 1 });
        expect(heard).toEqual([['a', 'b', 'c']]);

        stop();
        await answer({ data: dataOf(8, {}) });
        expect(heard).toHaveLength(1);
    });

    test('has a localStorage of their own', async () => {
        const { localStorage, mine, asked, answer } = await openMemory(
            dataOf(1, {}, { theme: ['dark', 1], sizes: [[1], 1] }),
        );
        expect(localStorage.getItem('theme')).toBe('dark');
        expect(localStorage.theme).toBe('dark');
        // It only has text, and leaves everything else alone...
        expect([localStorage.length, localStorage.key(0)]).toEqual([1, 'theme']);
        expect(localStorage.getItem('sizes')).toBeNull();
        expect(Object.keys(localStorage)).toEqual(['theme']);

        localStorage.setItem('count', 1 as unknown as string);
        localStorage.other = 'x';
        expect(localStorage.getItem('count')).toBe('1');
        expect(asked()).toMatchObject([
            { scope: 'mine', key: 'count', value: '"1"', version: undefined },
            { scope: 'mine', key: 'other', value: '"x"', version: undefined },
        ]);

        // It stays for as long as the tab does, also if it couldn't be saved...
        await answer({ refused: 1, reason: 'NotSaved' });
        expect(localStorage.getItem('count')).toBe('1');

        localStorage.clear();
        expect(localStorage).toHaveLength(0);
        expect(mine.all()).toEqual({ sizes: [1] });
        expect(() => localStorage.setItem('large', 'a'.repeat(70_000))).toThrow(DOMException);
    });

    test('hands on the newest of someone’s own at once, before the one before is saved', async () => {
        const { localStorage, mine, asked, answer, settle } = await openMemory(dataOf(1, {}));
        localStorage.setItem('draft', 'a');
        localStorage.setItem('draft', 'ab');
        localStorage.setItem('draft', 'abc');
        expect(asked().map(({ value }) => value)).toEqual(['"a"', '"ab"', '"abc"']);

        // One that fails takes nothing along that came after it...
        await answer({ refused: 1, reason: 'NotSaved' });
        await answer({ saved: 2 });
        await answer({ saved: 3, data: dataOf(2, {}, { draft: ['abc', 1] }) });
        expect(localStorage.getItem('draft')).toBe('abc');

        // An update works out its own first, and what comes after it still counts...
        const all = [mine.update('n', () => 1), mine.set('n', 2)].map(refusal);
        await settle();
        expect(asked()).toMatchObject([{ id: 4, value: '1' }]);
        await answer({ saved: 4, data: dataOf(3, {}, { n: [1, 1] }) });
        expect(asked()).toMatchObject([{ id: 5, value: '2' }]);
        await answer({ saved: 5, data: dataOf(4, {}, { n: [2, 2] }) });
        expect(await Promise.all(all)).toEqual(['saved', 'saved']);
        expect(mine.get('n')).toBe(2);
    });

    test('tries again to save the same text if it was not saved', async () => {
        const { localStorage, asked, answer } = await openMemory(dataOf(1, {}));
        localStorage.setItem('theme', 'dark');
        localStorage.setItem('theme', 'dark');
        expect(asked()).toMatchObject([{ id: 1, isKept: true }]);
        await answer({ refused: 1, reason: 'Full' });
        localStorage.setItem('theme', 'dark');
        expect(asked()).toMatchObject([{ id: 2, value: '"dark"' }]);
    });

    test('has room for a new value once the old one is gone', async () => {
        const large = 'a'.repeat(60_000);
        const { localStorage, asked } = await openMemory(
            dataOf(1, {}, Object.fromEntries([...'12345678'].map((key) => [key, [large, 1]]))),
        );
        localStorage.setItem('8', large.replace('a', 'b'));
        expect(asked()).toHaveLength(1);
        expect(() => localStorage.setItem('9', large)).toThrow(DOMException);
        expect(() => localStorage.setItem('🍵'.slice(0, 1), 'a')).toThrow(DOMException);
    });

    test('is only for this tab where nothing can be saved', async () => {
        const { localStorage, nanocrew, asked } = await openMemory();
        localStorage.setItem('theme', 'dark');
        expect(localStorage.getItem('theme')).toBe('dark');
        expect(nanocrew.canSave).toBe(false);
        expect(await refusal(nanocrew.shared.set('votes', 1))).toBe('ReadOnly');
        expect(nanocrew.shared.all()).toEqual({});
        expect(asked()).toEqual([]);
    });

    test('takes nothing that is too large or no JSON', async () => {
        const { shared, asked } = await openMemory(dataOf(1, {}));

        for (const [key, value] of [
            ['', 1],
            ['k'.repeat(201), 1],
            ['🍵'.slice(0, 1), 1],
            ['a', 'a'.repeat(64 * 1024)],
        ] as const) {
            expect(await refusal(shared.set(key, value))).toBe('Invalid');
        }

        expect(await refusal(shared.set('a', undefined))).toBe('TypeError');
        expect(asked()).toEqual([]);
        expect(shared.all()).toEqual({});
    });
});

describe('a message an artifact puts together', () => {
    const openOffers = async (canSend = true) => {
        const frame = await openFrame({ canSend });
        const { nanocrew } = frame.window as {
            nanocrew: { send: (text: unknown) => Promise<boolean>; canSend: boolean };
        };

        return { ...frame, nanocrew };
    };

    test('only asks the page around it, and hears whether someone sent it', async () => {
        const { nanocrew, offers, tell } = await openOffers();
        expect(nanocrew.canSend).toBe(true);

        const sent = nanocrew.send('Plan my week');
        const dismissed = nanocrew.send('And the next');
        expect(offers()).toEqual([
            { id: 1, text: 'Plan my week' },
            { id: 2, text: 'And the next' },
        ]);

        tell({ offered: 2, outcome: 'dismissed' });
        tell({ offered: 1, outcome: 'sent' });
        expect(await sent).toBe(true);
        expect(await dismissed).toBe(false);
    });

    test('is refused by name', async () => {
        const { nanocrew, offers, tell } = await openOffers();

        for (const wrong of [
            '',
            '  \n',
            '\u0085\u0000',
            'a'.repeat(4001),
            { text: 'a' },
            undefined,
        ]) {
            expect(await refusal(nanocrew.send(wrong))).toBe('Invalid');
        }

        expect(offers()).toEqual([]);

        const second = refusal(nanocrew.send('Another'));
        tell({ offered: 1, outcome: 'Waiting' });
        expect(await second).toBe('Waiting');
    });

    test('never leaves a frame that cannot send, such as one from a public link', async () => {
        const { nanocrew, offers, tell } = await openOffers(false);
        expect(nanocrew.canSend).toBe(false);
        expect(await refusal(nanocrew.send('Plan my week'))).toBe('ReadOnly');
        expect(offers()).toEqual([]);

        tell({ canSend: true });
        expect(nanocrew.canSend).toBe(true);
    });
});
