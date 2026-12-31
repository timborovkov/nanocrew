import { expect, test } from 'bun:test';

import example from '../../tests/fixtures/usage-report.json';
import { take } from './index';
import type { Setup } from './index';
import Limiter from './limiter';
import { fetchNames, NameList } from './names';

const NOW = new Date('2027-01-06T00:30:00Z');
const ADDRESS = '203.0.113.7';

interface Sent {
    url: string;
    init: RequestInit;
}

const batchOf = ({ body }: RequestInit) =>
    (JSON.parse(body as string) as { batch: { event: string; uuid: string }[] }).batch;

/** PostHog, with the results it gives for every event. */
function posthog(result = 'ok', status = 200) {
    const sent: Sent[] = [];
    const ask = ((url: string, init: RequestInit) => {
        sent.push({ url, init });
        const results = Object.fromEntries(batchOf(init).map(({ uuid }) => [uuid, { result }]));

        return Promise.resolve(Response.json({ results }, { status }));
    }) as unknown as typeof fetch;
    const events = () => sent.flatMap(({ init }) => batchOf(init));

    return { sent, ask, events };
}

/** The list of models, as models.dev has it. */
const list = (() =>
    Promise.resolve(
        Response.json(
            Object.fromEntries(
                ['anthropic', 'openai', 'google', 'xai', 'openrouter'].map((name) => [
                    name,
                    { models: name === 'openai' ? { 'gpt-x': {} } : {} },
                ]),
            ),
        ),
    )) as unknown as typeof fetch;

const env = (more: Partial<Setup> = {}): Setup => ({
    token: 'phc_test',
    names: new NameList(() => fetchNames(list)),
    perAddress: new Limiter(20),
    inAll: new Limiter(1000),
    ...more,
});
const post = (body: unknown) =>
    new Request('https://nanocrew-telemetry.timb.dev/v1/reports', {
        method: 'POST',
        headers: { 'CF-Connecting-IP': ADDRESS },
        body: typeof body === 'string' ? body : JSON.stringify(body),
    });

test('passes on what Nanocrew sends, without the address it came from', async () => {
    const { sent, ask, events } = posthog();
    const response = await take(post(example), env(), ask, NOW);

    expect(response.status).toBe(202);
    expect(sent).toHaveLength(1);
    expect(sent[0]?.url).toStartWith('https://eu.i.posthog.com/');
    expect(JSON.stringify(sent)).not.toContain(ADDRESS);
    expect(events().map(({ event }) => event)).toEqual([
        'install reported',
        'app connected',
        'app connected',
        'app connected',
        'channel connected',
        'channel connected',
        'model used',
        'model used',
        'error counted',
    ]);
    expect(events()[0]).toMatchObject({
        distinct_id: example.install,
        timestamp: '2027-01-05T12:00:00.000Z',
        options: { process_person_profile: false },
        properties: {
            people: '1',
            apps: 3,
            channels: 2,
            requests: 3,
            input_tokens: 305,
            output_tokens: 31,
        },
    });
});

test('the same report twice has the same events', async () => {
    const { ask, events } = posthog();

    await take(post(example), env(), ask, NOW);
    await take(post(example), env(), ask, NOW);

    const ids = events().map(({ uuid }) => uuid);

    expect(new Set(ids).size).toBe(9);
    expect(ids.slice(0, 9)).toEqual(ids.slice(9));
});

test('refuses anything that isn’t a report', async () => {
    const { sent, ask } = posthog();
    const [model] = example.models;
    const wrong = [
        'not JSON',
        null,
        [],
        { ...example, name: 'Ada' },
        { ...example, install: 'ada@example.com' },
        { ...example, people: '37' },
        { ...example, day: '2026-01-05' },
        { ...example, day: '2027-99-99' },
        { ...example, models: Array(101).fill(model) },
        { ...example, models: [{ ...model, requests: -1 }] },
        { ...example, models: [{ ...model, model: 'what someone wrote' }] },
        { ...example, models: [{ ...model, provider: 'mine' }] },
        { ...example, models: [{ ...model, requests: 1, input_tokens: 2e7 }] },
        { ...example, models: [{ ...model, requests: 9e5, input_tokens: 1e12 }] },
        { ...example, models: Array(3).fill({ ...model, requests: 9e5 }) },
        { ...example, apps: [{ app: 'What I wrote', connections: '1' }] },
        { ...example, apps: [{ app: 'notion', connections: '3' }] },
        { ...example, channels: ['carrier pigeon'] },
        { ...example, errors: [{ type: 'E', place: '/home/ada/notes', times: 1 }] },
    ];

    for (const body of wrong) {
        expect((await take(post(body), env(), ask, NOW)).status).toBe(422);
    }

    expect((await take(post('x'.repeat(70_000)), env(), ask, NOW)).status).toBe(413);
    expect(sent).toHaveLength(0);
});

test('passes on only names that are on a public list', async () => {
    const { ask, events } = posthog();
    const [model] = example.models;
    const report = {
        ...example,
        apps: [
            { app: 'buy-my-thing', connections: '1' },
            { app: 'other', connections: '1' },
        ],
        models: [model, { ...model, model: 'buy-my-thing' }, { ...model, model: 'and-this' }],
        errors: [],
    };

    expect((await take(post(report), env(), ask, NOW)).status).toBe(202);
    expect(JSON.stringify(events())).not.toContain('buy-my-thing');
    expect(events().filter(({ event }) => event === 'app connected')).toHaveLength(1);
    expect(events().filter(({ event }) => event === 'model used')).toMatchObject([
        { properties: { model: 'gpt-x', requests: 2 } },
        { properties: { model: 'other', requests: 4, input_tokens: 600 } },
    ]);
});

test('counts errors only by what looks like code', async () => {
    const { ask, events } = posthog();
    const at = 'src/actions/runs.rs:12';
    const errors = [
        { type: 'app::ai::RunFailure', place: at, times: 1 },
        { type: 'alloc::boxed::Box<dyn core::error::Error + Send>', place: at, times: 2 },
        { type: 'alloc::boxed::Box<Buy my thing>', place: at, times: 3 },
        { type: 'Buy my thing at https://a.test', place: at, times: 4 },
        { type: '&str', place: at, times: 5 },
        { type: 'app::ai::RunFailure', place: 'src/BUY-MY-THING:1', times: 6 },
    ];

    expect((await take(post({ ...example, errors }), env(), ask, NOW)).status).toBe(202);
    expect(events().filter(({ event }) => event === 'error counted')).toMatchObject([
        { properties: { type: 'app::ai::RunFailure', place: at, times: 1 } },
        { properties: { type: 'alloc::boxed::Box', place: at, times: 5 } },
        { properties: { type: 'other', place: at, times: 9 } },
        { properties: { type: 'app::ai::RunFailure', place: 'elsewhere', times: 6 } },
    ]);
});

test('goes on with the last list of models while there’s no new one', async () => {
    let isDown = true;
    const names = new NameList(() =>
        isDown ? Promise.reject(new Error('down')) : fetchNames(list),
    );
    const later = new Date(NOW.getTime() + 2 * 24 * 60 * 60 * 1000);

    expect((await take(post(example), env({ names }), posthog().ask, NOW)).status).toBe(503);
    isDown = false;
    expect((await names.get(NOW))?.has('open_ai', 'gpt-x')).toBeTrue();
    isDown = true;
    expect((await names.get(later))?.has('open_ai', 'gpt-x')).toBeTrue();
});

test('limits how many come in for a minute', async () => {
    const { sent, ask } = posthog();

    for (const more of [{ perAddress: new Limiter(1) }, { inAll: new Limiter(1) }]) {
        const setup = env(more);
        const status = async (now: Date) => (await take(post(example), setup, ask, now)).status;

        expect(await status(NOW)).toBe(202);
        expect(await status(NOW)).toBe(429);
        expect(await status(new Date(NOW.getTime() + 60_000))).toBe(202);
    }

    expect(sent).toHaveLength(4);
});

test('one address doesn’t use up what another may send', () => {
    const limiter = new Limiter(1);

    expect(limiter.allows('one', NOW)).toBeTrue();
    expect(limiter.allows('one', NOW)).toBeFalse();
    expect(limiter.allows('other', NOW)).toBeTrue();
});

test('says when an install should try again', async () => {
    const status = async (ask: typeof fetch, more?: Partial<Setup>) =>
        (await take(post(example), env(more), ask, NOW)).status;
    const down = (() => Promise.reject(new Error('down'))) as unknown as typeof fetch;

    expect(await status(posthog().ask, { token: undefined })).toBe(503);
    expect(await status(posthog('ok', 500).ask)).toBe(502);
    expect(await status(posthog('retry').ask)).toBe(502);
    expect(await status(down)).toBe(502);
});

test('shows a visitor the guide', async () => {
    const visit = (path: string) =>
        take(new Request(`https://nanocrew-telemetry.timb.dev${path}`), env());

    expect((await visit('/')).headers.get('location')).toContain('docs/telemetry.md');
    expect((await visit('/v1/reports')).status).toBe(405);
    expect((await visit('/other')).status).toBe(404);
});
