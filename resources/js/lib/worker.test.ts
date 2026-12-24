import { afterEach, beforeEach, describe, expect, setSystemTime, spyOn, test } from 'bun:test';
import { readFileSync } from 'node:fs';

import { isForMembers } from '@/lib/worker';

const ORIGIN = 'https://nanocrew.test';
const CODE = readFileSync(`${import.meta.dir}/../../../public/sw.js`, 'utf8');

type Answer = (question: unknown) => unknown;

/** A window of the app, and what it answers the worker. Without an answer, it's asleep. */
function page(path: string, answer?: Answer) {
    const asked: unknown[] = [];

    return {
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
                port.postMessage(answer(question));
            }
        },
    };
}

const at = (path: string, isFree = true) =>
    page(path, (question) => (question === 'where' ? { href: ORIGIN + path, isFree } : 'going'));

/** `public/sw.js`, in a browser with these windows. */
function start(pages: ReturnType<typeof page>[] = []) {
    const listeners = new Map<string, (event: unknown) => void>();
    const opened: string[] = [];
    const scope = {
        location: { origin: ORIGIN },
        addEventListener: (name: string, listener: (event: unknown) => void) =>
            listeners.set(name, listener),
        clients: {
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
        opened,
        visit: (path: string, mode = 'navigate') =>
            fire('fetch', { request: { url: ORIGIN + path, method: 'GET', mode } }),
        share: (fields: Record<string, string | File>) => {
            const form = new FormData();
            Object.entries(fields).forEach(([name, value]) => form.append(name, value));

            return fire('fetch', {
                request: {
                    url: `${ORIGIN}/share`,
                    method: 'POST',
                    mode: 'navigate',
                    formData: () => Promise.resolve(form),
                },
            });
        },
        take: async () => {
            const answers: unknown[] = [];
            await fire('message', {
                data: 'take-shared',
                ports: [{ postMessage: (answer: unknown) => answers.push(answer) }],
            });

            return answers[0] as { text: string; files: File[] } | undefined;
        },
        forget: () => fire('message', { data: 'forget-shared' }),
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

test('whoever only has a link to a page gets no worker', () => {
    expect(isForMembers('/p/abc')).toBe(false);
    expect(isForMembers('/pages/1')).toBe(true);
    expect(isForMembers('/')).toBe(true);
});

describe('loading a page', () => {
    test('shows our own when the server is not there', async () => {
        const { visit } = start();

        server(() => Promise.reject(new TypeError('Failed to fetch')));
        expect(await (await visit('/nanos/1'))?.text()).toContain('Can’t reach Nanocrew');

        for (const status of [502, 503, 504]) {
            server(() => Promise.resolve(new Response('Bad gateway', { status })));
            // One after the other, because they share the server...
            // oxlint-disable-next-line no-await-in-loop
            expect(await (await visit('/nanos/1'))?.text()).toContain('Can’t reach Nanocrew');
        }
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

describe('sharing', () => {
    const shared = { title: 'A page', text: 'Read https://a.test', url: 'https://a.test' };

    test('waits for the page that asks for it, once', async () => {
        const { share, take } = start();
        const answer = await share({ ...shared, files: new File(['x'], 'a.txt') });

        expect(answer?.status).toBe(303);
        const taken = await take();
        expect(taken?.text).toBe('A page\nRead https://a.test');
        expect(taken?.files.map(({ name }) => name)).toEqual(['a.txt']);
        expect(await take()).toBeUndefined();
    });

    test('is gone after two minutes, and when someone signs out', async () => {
        const { share, take, forget } = start();

        await share(shared);
        await forget();
        expect(await take()).toBeUndefined();

        await share(shared);
        setSystemTime(Date.now() + 2 * 60_000);
        expect(await take()).toBeUndefined();
    });

    test('goes to an open window without loading a page', async () => {
        const open = page('/nanos/1', () => 'taken');
        const { share, take } = start([page('/nanos/2', () => 'no'), open]);

        expect((await share(shared))?.status).toBe(204);
        expect(open.asked).toHaveLength(1);
        expect(await take()).toBeUndefined();
    });

    test('never goes to a page for people without an account', async () => {
        const link = page('/p/abc', () => 'taken');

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

    test('never leaves the app', async () => {
        const { choose, opened } = start();
        await choose('https://elsewhere.test/a');

        expect(opened).toEqual([ORIGIN]);
    });
});
