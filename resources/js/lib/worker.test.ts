import { afterEach, beforeEach, describe, expect, setSystemTime, spyOn, test } from 'bun:test';
import { readFileSync } from 'node:fs';

import { oneByOne } from '@/lib/one-by-one.fake';

const ORIGIN = 'https://nanocrew.test';
const CODE = readFileSync(`${import.meta.dir}/../../../public/sw.js`, 'utf8');

type Answer = (question: unknown) => unknown;

let windows = 0;

/** A window of the app, and what it answers the worker. Without an answer, it's asleep. */
function page(path: string, answer?: Answer, visibilityState = 'hidden') {
    const asked: unknown[] = [];
    windows += 1;

    return {
        id: String(windows),
        visibilityState,
        url: ORIGIN + path,
        asked,
        focused: 0,
        focus() {
            this.focused += 1;

            return Promise.resolve();
        },
        postMessage(question: unknown, [port]: [MessagePort]) {
            asked.push(question);

            if (answer) {
                void Promise.resolve(answer(question)).then((given) => port.postMessage(given));
            }
        },
    };
}

const at = (path: string, isFree = true) =>
    page(path, (question) => (question === 'where' ? { href: ORIGIN + path, isFree } : 'going'));

/** The installed app, open for this person, with what it has already. */
const app = (person: string, shares: object[] = []) =>
    page('/nanos/1', (question) => (question === 'takes' ? { person, shares } : 'taken'));

interface Share {
    id: string;
    text: string;
    files: File[];
    isLeftOut?: boolean;
}

/** `public/sw.js`, in a browser with these windows. */
function start(pages: ReturnType<typeof page>[] = [], navigator?: object) {
    const icon: number[] = [];
    const notified: string[] = [];
    const listeners = new Map<string, (event: unknown) => void>();
    const opened: string[] = [];
    const calls: string[] = [];
    const scope = {
        location: { origin: ORIGIN },
        navigator: navigator ?? {
            setAppBadge: (count: number) => Promise.resolve(icon.push(count)),
            clearAppBadge: () => Promise.resolve(icon.push(0)),
        },
        registration: {
            showNotification: (title: string) => Promise.resolve(notified.push(title)),
        },
        skipWaiting: () => Promise.resolve(calls.push('skipWaiting')),
        addEventListener: (name: string, listener: (event: unknown) => void) =>
            listeners.set(name, listener),
        clients: {
            claim: () => Promise.resolve(calls.push('claim')),
            matchAll: () => Promise.resolve(pages),
            openWindow: (url: string) => Promise.resolve(opened.push(url)),
        },
    };

    // oxlint-disable-next-line typescript/no-implied-eval -- It's our own file, and no module.
    const run = new Function('self', CODE) as (self: unknown) => void;
    run(scope);

    const fire = async (name: string, event: object) => {
        let done: unknown;
        const wait = (result: unknown) => {
            done = result;
        };

        listeners.get(name)?.({ ...event, respondWith: wait, waitUntil: wait });

        return (await done) as Response | undefined;
    };

    return {
        icon,
        notified,
        opened,
        calls,
        fire,
        visit: (path: string, mode = 'navigate') =>
            fire('fetch', { request: { url: ORIGIN + path, method: 'GET', mode } }),
        share: (fields: Record<string, string | File> | null, from = 'about:client') => {
            const form = new FormData();
            Object.entries(fields ?? {}).forEach(([name, value]) => form.append(name, value));

            return fire('fetch', {
                request: {
                    url: `${ORIGIN}/share`,
                    method: 'POST',
                    mode: 'navigate',
                    referrer: from,
                    headers: new Headers(),
                    formData: () =>
                        fields ? Promise.resolve(form) : Promise.reject(new TypeError('No form')),
                },
            });
        },
        /** What a page tells it, and what it has then. */
        tell: async (data: object) => {
            const answers: unknown[] = [];
            await fire('message', {
                data,
                ports: [{ postMessage: (answer: unknown) => answers.push(answer) }],
            });

            return answers[0] as Share[];
        },
        choose: (path: string) =>
            fire('notificationclick', { notification: { close: () => undefined, data: path } }),
    };
}

const request = spyOn(globalThis, 'fetch');
const server = (answer: () => Promise<Response>) =>
    request.mockImplementation(Object.assign(answer, { preconnect: () => undefined }));

beforeEach(() => {
    // Bun wants a whole address here, and a worker doesn't...
    spyOn(Response, 'redirect').mockImplementation(
        (url, status) => new Response(null, { status, headers: { location: String(url) } }),
    );
});

afterEach(() => {
    setSystemTime();
    request.mockReset();
});

describe('a notification', () => {
    const push = (data: object) => ({ data: { json: () => ({ title: 'Ada', ...data }) } });

    test('puts what waits on the icon, and takes it away', async () => {
        const { fire, icon, notified } = start();

        await fire('push', push({ waiting: 2 }));
        await fire('push', push({ waiting: 0 }));
        // One from before an update says nothing about it...
        await fire('push', push({}));

        expect(icon).toEqual([2, 0]);
        expect(notified).toHaveLength(3);
    });

    test('shows without an icon that can have a number', async () => {
        const { fire, notified } = start([], {});

        await fire('push', push({ waiting: 2 }));

        expect(notified).toEqual(['Ada']);
    });
});

describe('loading a page', () => {
    test('shows our own when the server is not there', async () => {
        const { visit } = start();

        server(() => Promise.reject(new TypeError('Failed to fetch')));
        expect(await (await visit('/nanos/1'))?.text()).toContain('Can’t reach Nanocrew');

        await oneByOne([502, 503, 504], async (status) => {
            server(() => Promise.resolve(new Response('Bad gateway', { status })));
            expect(await (await visit('/nanos/1'))?.text()).toContain('Can’t reach Nanocrew');
        });
    });

    test('says there how long something shared waits', async () => {
        server(() => Promise.reject(new TypeError('Failed to fetch')));

        expect(await (await start().visit('/share'))?.text()).toContain('What you shared waits');
    });

    test('leaves what Nanocrew itself says alone', async () => {
        const { visit } = start();

        server(() =>
            Promise.resolve(new Response('Ours', { status: 503, headers: { vary: 'X-Inertia' } })),
        );
        expect(await (await visit('/nanos/1'))?.text()).toBe('Ours');
        server(() => Promise.resolve(new Response('Broken', { status: 500 })));
        expect(await (await visit('/nanos/1'))?.text()).toBe('Broken');
    });

    test.each(['/p/abc', '/uploads/1', '/nanos/1/files/a.txt', '/pages/1/pictures/2'])(
        'stays out of %s',
        async (path) => expect(await start().visit(path)).toBeUndefined(),
    );

    test('stays out of everything that is not a page', async () => {
        expect(await start().visit('/nanos/1', 'cors')).toBeUndefined();
    });
});

test('a new one takes over at once', async () => {
    const { fire, calls } = start();
    await fire('install', {});
    await fire('activate', {});

    expect(calls).toEqual(['skipWaiting', 'claim']);
});

describe('sharing', () => {
    const shared = { title: 'A page', text: 'Read https://a.test', url: 'https://a.test' };
    const texts = (shares: Share[]) => shares.map(({ text }) => text);

    test('waits until it is in a chat, however often a page loads', async () => {
        const { share, tell } = start();
        const answer = await share({ ...shared, files: new File(['x'], 'a.txt') });

        expect(answer?.status).toBe(303);
        await tell({ person: '1' });
        const [found] = await tell({ person: '1' });
        expect(found?.text).toBe('A page\nRead https://a.test');
        expect(found?.files.map(({ name }) => name)).toEqual(['a.txt']);
        expect(await tell({ done: [found?.id] })).toEqual([]);
    });

    test('adds to what waits, in order', async () => {
        const { share, tell } = start();
        await share({ text: 'one' });
        await share({ text: 'two' });

        expect(texts(await tell({ person: '1' }))).toEqual(['one', 'two']);
    });

    test('is gone after two minutes, unless a page still has it', async () => {
        const { share, tell } = start();
        await share(shared);
        const keep = await tell({ person: '1' });

        setSystemTime(Date.now() + 90_000);
        await tell({ keep });
        setSystemTime(Date.now() + 90_000);
        expect(await tell({ person: '1' })).toHaveLength(1);
        setSystemTime(Date.now() + 2 * 60_000);
        expect(await tell({ person: '1' })).toEqual([]);
    });

    test('waits longer for the first page, such as without a connection', async () => {
        const { share, tell } = start();
        await share(shared);

        setSystemTime(Date.now() + 30 * 60_000);
        expect(await tell({ person: '1' })).toHaveLength(1);
        setSystemTime(Date.now() + 2 * 60_000);
        expect(await tell({ person: '1' })).toEqual([]);

        await share(shared);
        setSystemTime(Date.now() + 60 * 60_000);
        expect(await tell({ person: '1' })).toEqual([]);
    });

    test('takes nothing from another site', async () => {
        const open = app('1');
        const { share, tell } = start([open]);

        expect((await share(shared, 'https://elsewhere.test/'))?.status).toBe(303);
        expect(open.asked).toEqual([]);
        expect(await tell({ person: '1' })).toEqual([]);

        await oneByOne(['', 'about:client', `${ORIGIN}/share`], async (from) => {
            expect((await share(shared, from))?.status).toBe(204);
        });
    });

    test('opens the page when there is no form in it', async () => {
        const { share, tell } = start();
        const answer = await share(null);

        expect(answer?.headers.get('location')).toBe('/share');
        expect(await tell({ person: '1' })).toEqual([]);
    });

    test('is only for whoever was there', async () => {
        const { share, tell } = start();

        await share(shared);
        expect(await tell({ person: '' })).toEqual([]);
        expect(await tell({ person: '1' })).toEqual([]);
    });

    test('is only for whoever comes first, if nobody was there yet', async () => {
        const { share, tell } = start();

        // Nobody has said who it is yet, so it's whoever comes first...
        await share(shared);
        expect(await tell({ person: '1' })).toHaveLength(1);
        expect(await tell({ person: '2' })).toEqual([]);
        expect(await tell({ person: '1' })).toEqual([]);

        await share(shared);
        expect(await tell({ person: '' })).toEqual([]);
        await share(shared);
        expect(await tell({ person: '1' })).toEqual([]);

        // An old page of someone else still had something...
        await tell({ keep: [{ id: 'a', person: '2', text: 'Theirs', files: [] }] });
        expect(await tell({ person: '1' })).toEqual([]);
    });

    test('goes to an open window without loading a page, and stays here too', async () => {
        const open = app('1', [{ id: 'a', text: 'before', files: [], person: '1' }]);
        const { share, tell } = start([page('/nanos/2', () => false), open]);

        expect((await share({ text: 'now' }))?.status).toBe(204);
        expect(open.asked).toMatchObject(['takes', { share: { text: 'now', person: '1' } }]);
        expect(texts(await tell({ person: '1' }))).toEqual(['before', 'now']);
    });

    test('does not go to a window that still shows someone else', async () => {
        const old = app('1');
        const { share, tell } = start([old]);
        await tell({ person: '2' });

        expect((await share(shared))?.status).toBe(303);
        expect(old.asked).toEqual(['takes']);
    });

    test('goes to nobody if they signed out before a window took it', async () => {
        const { share, tell } = start([
            page('/nanos/1', async (question) => {
                await tell({ person: '' });

                return question === 'takes' ? { person: '1', shares: [] } : 'taken';
            }),
        ]);
        await tell({ person: '1' });

        expect((await share(shared))?.status).toBe(303);
        expect(await tell({ person: '1' })).toEqual([]);
    });

    test('waits for a busy window in front of someone, and not for one that is asleep', async () => {
        const late = async (question: unknown) => {
            await Bun.sleep(1300);

            return question === 'takes' ? { person: '1', shares: [] } : 'taken';
        };

        expect((await start([page('/nanos/1', late, 'visible')]).share(shared))?.status).toBe(204);
        expect((await start([page('/nanos/1', late)]).share(shared))?.status).toBe(303);
    });

    test('has a limit, and what came first stays', async () => {
        const { share, tell } = start();
        const big = new File([new Uint8Array(101 * 1024 * 1024)], 'film.mp4');

        await share({ text: 'first' });
        await share({ text: 'film', files: big });
        expect(await tell({ person: '1' })).toMatchObject([
            { text: 'first' },
            { text: '', files: [], isLeftOut: true },
        ]);

        await oneByOne(
            Array.from({ length: 20 }, (_, i) => String(i)),
            async (text) => {
                await share({ text });
            },
        );

        const found = await tell({ person: '1' });
        expect(found.length).toBeLessThanOrEqual(11);
        expect(found[0]?.text).toBe('first');
        expect(found.filter(({ isLeftOut }) => isLeftOut)).toHaveLength(1);
    });

    test.each(['/p/abc', '/guest/5/app'])('never goes to %s', async (path) => {
        const link = page(path, () => ({ person: '1', shares: [] }));

        expect((await start([link]).share(shared))?.status).toBe(303);
        expect(link.asked).toEqual([]);
    });
});

describe('choosing a notification', () => {
    test('shows the window that has the chat', async () => {
        const [other, right] = [at('/nanos/1'), at('/nanos/2', false)];
        const { choose, opened } = start([other, right]);
        await choose('/nanos/2');

        expect([other.focused, right.focused]).toEqual([0, 1]);
        expect(opened).toEqual([]);
    });

    test('otherwise takes one where nothing gets lost', async () => {
        const [form, free] = [at('/settings/models', false), at('/nanos/1')];
        await start([form, free]).choose('/nanos/2');

        expect([form.focused, free.focused]).toEqual([0, 1]);
        expect(free.asked.at(-1)).toEqual({ open: `${ORIGIN}/nanos/2` });
    });

    test('opens a window if there is none, or none that answers', async () => {
        const none = start([at('/p/abc')]);
        await none.choose('/nanos/2');
        expect(none.opened).toEqual([`${ORIGIN}/nanos/2`]);

        const asleep = start([page('/nanos/1')]);
        await asleep.choose('/nanos/2');
        expect(asleep.opened).toEqual([`${ORIGIN}/nanos/2`]);
    });

    test('takes one that shows an artifact, but never the artifact’s own', async () => {
        const inOurs = at('/pages/5/app');
        await start([inOurs]).choose('/nanos/2');
        expect(inOurs.focused).toBe(1);

        // Also once they went on to its chat there...
        const itsOwn = page('/nanos/2', () => ({
            href: `${ORIGIN}/nanos/2`,
            isFree: true,
            isArtifact: true,
        }));
        const { choose, opened } = start([itsOwn]);
        await choose('/nanos/2');
        expect(itsOwn.focused).toBe(0);
        expect(opened).toEqual([`${ORIGIN}/nanos/2`]);
    });

    test('never leaves the app', async () => {
        const { choose, opened } = start();
        await choose('https://elsewhere.test/a');

        expect(opened).toEqual([ORIGIN]);
    });
});
