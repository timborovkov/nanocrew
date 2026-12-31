import APPS from './apps.json';
import type { Names } from './names';

/** What an install says about one day. `src/actions/telemetry.rs` makes it, and `docs/telemetry.md` explains it. */
export interface Report {
    install: string;
    day: string;
    version: string;
    computers: string;
    people: string;
    nanos: string;
    runs: string;
    apps: AppUse[];
    channels: string[];
    models: ModelUse[];
    errors: ErrorCount[];
}

interface AppUse {
    app: string;
    connections: string;
}

interface ModelUse {
    provider: string | null;
    model: string;
    requests: number;
    input_tokens: number;
    output_tokens: number;
}

interface ErrorCount {
    type: string;
    place: string;
    times: number;
}

type Check = (value: unknown) => boolean;

const ABOUT = ['0', '1', '2-5', '6-20', '21-100', '101-500', '501+'];
const PLACES = ['local', 'railway', 'e2b', 'daytona'];
const CHANNELS = ['telegram', 'mail', 'slack', 'whatsapp', 'teams', 'lark', 'sms'];
const PROVIDERS = [
    'anthropic',
    'open_ai',
    'chat_gpt',
    'open_router',
    'gemini',
    'xai',
    'compatible',
    null,
];
const OTHER = 'other';
const ELSEWHERE = 'elsewhere';
/** How Rust writes a type, up to what's in its angle brackets, and one of our files. */
const TYPE = /^[a-z][a-z0-9_]{0,40}(::[A-Za-z_][A-Za-z0-9_]{0,40}){1,6}$/;
const PLACE = /^src(\/[a-z][a-z0-9_]{0,40}){0,6}\/[a-z][a-z0-9_]{0,40}\.rs:\d{1,6}$/;
const KNOWN_APPS = new Set([...APPS, 'composio']);

/** More than any install does in a day. What's above is made up. */
const MOST_REQUESTS = 1e6;
const MOST_TOKENS = 1e11;
const MOST_TOKENS_EACH = 1e7;
const MOST_TIMES = 1e6;
const DAY = 24 * 60 * 60 * 1000;

const matches =
    (pattern: RegExp): Check =>
    (value) =>
        typeof value === 'string' && pattern.test(value);
const oneOf =
    (values: string[]): Check =>
    (value) =>
        typeof value === 'string' && values.includes(value);
const upTo =
    (most: number): Check =>
    (value) =>
        typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= most;

/** Whether it has these fields and no others, so nothing unexpected is passed on. */
const hasOnly =
    (fields: Record<string, Check>): Check =>
    (value) =>
        typeof value === 'object' &&
        value !== null &&
        Object.keys(value).length === Object.keys(fields).length &&
        Object.entries(fields).every(
            ([name, check]) =>
                Object.hasOwn(value, name) && check((value as Record<string, unknown>)[name]),
        );
const listOf =
    (most: number, check: Check): Check =>
    (value) =>
        Array.isArray(value) && value.length <= most && value.every(check);

const isReport = hasOnly({
    install: matches(/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/),
    day: matches(/^\d{4}-\d{2}-\d{2}$/),
    version: matches(/^\d+\.\d+\.\d+[\w.+-]{0,30}$/),
    computers: oneOf(PLACES),
    people: oneOf(ABOUT),
    nanos: oneOf(ABOUT),
    runs: oneOf(ABOUT),
    apps: listOf(
        200,
        hasOnly({ app: matches(/^[a-z0-9-]{1,50}$/), connections: oneOf(ABOUT.slice(1)) }),
    ),
    channels: listOf(CHANNELS.length, oneOf(CHANNELS)),
    models: listOf(
        100,
        hasOnly({
            provider: (value) => PROVIDERS.includes(value as string | null),
            model: matches(/^[\w.:/@+~-]{1,150}$/),
            requests: upTo(MOST_REQUESTS),
            input_tokens: upTo(MOST_TOKENS),
            output_tokens: upTo(MOST_TOKENS),
        }),
    ),
    errors: listOf(
        50,
        hasOnly({
            type: matches(/^[\x20-\x7e]{1,120}$/),
            place: matches(/^(elsewhere|src\/[\w/.-]{1,100}:\d{1,6})$/),
            times: upTo(MOST_TIMES),
        }),
    ),
});

const sum = (numbers: number[]) => numbers.reduce((total, number) => total + number, 0);

/** Whether someone could have used that much in a day. */
function isPossible({ models }: Report): boolean {
    const tokens = (use: ModelUse) => use.input_tokens + use.output_tokens;

    return (
        sum(models.map(({ requests }) => requests)) <= MOST_REQUESTS &&
        sum(models.map(tokens)) <= MOST_TOKENS &&
        models.every((use) => tokens(use) <= use.requests * MOST_TOKENS_EACH)
    );
}

/**
 * The same report with only names from public lists, so nobody can put words of their own in it. An install does
 * this too, but anyone can send a report. A newer one may also know an app that this server doesn't yet. There's no list
 * of errors, so those only have to look like a type and a file of ours.
 */
export function withKnownNames(report: Report, names: Names): Report {
    const models = new Map<string, ModelUse>();
    const apps = new Map<string, AppUse>();
    const errors = new Map<string, ErrorCount>();

    for (const use of report.models) {
        const model = names.has(use.provider, use.model) ? use.model : OTHER;
        const key = `${use.provider} ${model}`;
        const same = models.get(key);

        models.set(key, {
            provider: use.provider,
            model,
            requests: use.requests + (same?.requests ?? 0),
            input_tokens: use.input_tokens + (same?.input_tokens ?? 0),
            output_tokens: use.output_tokens + (same?.output_tokens ?? 0),
        });
    }

    for (const { app, connections } of report.apps) {
        const known = KNOWN_APPS.has(app) ? app : OTHER;

        apps.set(known, apps.get(known) ?? { app: known, connections });
    }

    for (const error of report.errors) {
        const [name = ''] = error.type.split('<');
        const type = TYPE.test(name) ? name : OTHER;
        const place = PLACE.test(error.place) ? error.place : ELSEWHERE;
        const key = `${type} ${place}`;

        errors.set(key, { type, place, times: error.times + (errors.get(key)?.times ?? 0) });
    }

    return {
        ...report,
        errors: [...errors.values()],
        apps: [...apps.values()],
        channels: [...new Set(report.channels)],
        models: [...models.values()],
    };
}

/** The report, if it's one from the last few days. A clock can be off by one. */
export function readReport(body: string, now: Date): Report | undefined {
    let value: unknown;

    try {
        value = JSON.parse(body);
    } catch {
        return undefined;
    }

    if (!isReport(value)) {
        return undefined;
    }

    const report = value as Report;
    const age = now.getTime() - Date.parse(`${report.day}T00:00:00Z`);

    return age > -DAY && age < 4 * DAY && isPossible(report) ? report : undefined;
}
