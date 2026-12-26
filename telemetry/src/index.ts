/**
 * Takes the usage reports of Nanocrew installs at nanocrew-telemetry.timb.dev and passes them on to PostHog.
 * It checks each one, and keeps and logs nothing itself. The address a report came from is never passed on: it's only
 * used to limit how many one address may send in a minute.
 */
import Limiter from './limiter';
import { NameList } from './names';
import { eventsOf, send } from './posthog';
import { readReport, withKnownNames } from './report';

export interface Setup {
    /** The project's token at PostHog. */
    token: string | undefined;
    names: NameList;
    perAddress: Limiter;
    inAll: Limiter;
}

const PATH = '/v1/reports';
const MAX_BYTES = 64 * 1024;
const GUIDE = 'https://github.com/timborovkov/nanocrew/blob/main/docs/telemetry.md';

const answer = (status: number, text: string) => new Response(`${text}\n`, { status });

/** The body, unless it's too long. What a request says about its length can be wrong. */
async function read(request: Request): Promise<string | undefined> {
    const chunks: Uint8Array[] = [];
    let size = 0;

    for await (const chunk of request.body ?? []) {
        size += chunk.byteLength;

        if (size > MAX_BYTES) {
            return undefined;
        }

        chunks.push(chunk);
    }

    return new Blob(chunks as BlobPart[]).text();
}

export async function take(
    request: Request,
    { token, names, perAddress, inAll }: Setup,
    ask: typeof fetch = fetch,
    now = new Date(),
): Promise<Response> {
    const { pathname } = new URL(request.url);

    if (pathname === '/' && request.method === 'GET') {
        return Response.redirect(GUIDE, 302);
    }
    if (pathname !== PATH) {
        return answer(404, 'There’s nothing here.');
    }
    if (request.method !== 'POST') {
        return answer(405, 'Send a report with POST.');
    }

    // Cloudflare is in front, and says who called...
    const address = request.headers.get('CF-Connecting-IP') ?? '';
    const allowed = perAddress.allows(address, now) && inAll.allows('all', now);

    if (!allowed) {
        return answer(429, 'That’s too many reports. Try again later.');
    }

    const body = await read(request);

    if (body === undefined) {
        return answer(413, 'That’s too long for a report.');
    }

    const report = readReport(body, now);

    if (!report) {
        return answer(422, 'That isn’t a usage report.');
    }
    const known = token && (await names.get(now));

    if (!token || !known) {
        return answer(503, 'Reports can’t be taken right now.');
    }

    // An install tries again an hour later...
    const isTaken = await send(await eventsOf(withKnownNames(report, known)), token, ask).catch(
        () => false,
    );

    return isTaken
        ? answer(202, 'Thank you.')
        : answer(502, 'Reports can’t be passed on right now.');
}

if (import.meta.main) {
    const setup: Setup = {
        token: Bun.env.POSTHOG_TOKEN,
        names: new NameList(),
        perAddress: new Limiter(20),
        inAll: new Limiter(1000),
    };

    Bun.serve({
        port: Bun.env.PORT ?? 8080,
        // An error page would show our code...
        development: false,
        fetch: (request) => take(request, setup),
    });
}
