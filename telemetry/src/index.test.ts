import { expect, test } from 'bun:test';

import example from '../../tests/fixtures/usage-report.json';
import { take } from './index';
import type { Setup } from './index';
import Limiter from './limiter';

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

const env = (more: Partial<Setup> = {}): Setup => ({
    token: 'phc_test',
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
        'model used',
        'model used',
        'error counted',
    ]);
    expect(events()[0]).toMatchObject({
        distinct_id: example.install,
        timestamp: '2027-01-05T12:00:00.000Z',
        options: { process_person_profile: false },
        properties: { people: '1', requests: 3, input_tokens: 305, output_tokens: 31 },
    });
});

test('the same report twice has the same events', async () => {
    const { ask, events } = posthog();

    await take(post(example), env(), ask, NOW);
    await take(post(example), env(), ask, NOW);

    const ids = events().map(({ uuid }) => uuid);

    expect(new Set(ids).size).toBe(4);
    expect(ids.slice(0, 4)).toEqual(ids.slice(4));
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
        { ...example, errors: [{ type: 'E', place: '/home/ada/notes', times: 1 }] },
    ];

    for (const body of wrong) {
        expect((await take(post(body), env(), ask, NOW)).status).toBe(422);
    }

    expect((await take(post('x'.repeat(70_000)), env(), ask, NOW)).status).toBe(413);
    expect(sent).toHaveLength(0);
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
