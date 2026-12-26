/** What an install says about one day. `src/actions/telemetry.rs` makes it, and `docs/telemetry.md` explains it. */
export interface Report {
    install: string;
    day: string;
    version: string;
    computers: string;
    people: string;
    nanos: string;
    runs: string;
    models: ModelUse[];
    errors: ErrorCount[];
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
const MOST = 1e13;
const DAY = 24 * 60 * 60 * 1000;

const matches =
    (pattern: RegExp): Check =>
    (value) =>
        typeof value === 'string' && pattern.test(value);
const oneOf =
    (values: string[]): Check =>
    (value) =>
        typeof value === 'string' && values.includes(value);
const isCount: Check = (value) =>
    typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= MOST;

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
    models: listOf(
        100,
        hasOnly({
            provider: (value) => value === null || matches(/^[a-z_]{1,30}$/)(value),
            model: matches(/^[\w.:/@+~-]{1,150}$/),
            requests: isCount,
            input_tokens: isCount,
            output_tokens: isCount,
        }),
    ),
    errors: listOf(
        50,
        hasOnly({
            type: matches(/^[\x20-\x7e]{1,120}$/),
            place: matches(/^(elsewhere|src\/[\w/.-]{1,100}:\d{1,6})$/),
            times: isCount,
        }),
    ),
});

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

    return age > -DAY && age < 4 * DAY ? report : undefined;
}
