import type { Report } from './report';

const ENDPOINT = 'https://eu.i.posthog.com/i/v1/analytics/events';

interface Event {
    event: string;
    uuid: string;
    distinct_id: string;
    timestamp: string;
    options: { process_person_profile: false; disable_skew_correction: true };
    properties: Record<string, unknown>;
}

/** The same ID for the same thing, so a report that comes twice counts once. */
async function idOf(...parts: string[]): Promise<string> {
    const bytes = new Uint8Array(
        await crypto.subtle.digest('SHA-256', new TextEncoder().encode(parts.join('\n'))),
    ).slice(0, 16);
    bytes[6] = (bytes[6]! & 0x0f) | 0x80;
    bytes[8] = (bytes[8]! & 0x3f) | 0x80;
    const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');

    return hex.replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, '$1-$2-$3-$4-$5');
}

const sum = (numbers: number[]) => numbers.reduce((total, number) => total + number, 0);

/**
 * One event for the install, one for each app, channel, model and kind of error, because PostHog can't
 * add up what's inside a list.
 */
export function eventsOf({ apps, channels, models, errors, ...about }: Report): Promise<Event[]> {
    const make = async (
        event: string,
        what: string,
        properties: Record<string, unknown>,
    ): Promise<Event> => ({
        event,
        uuid: await idOf(about.install, about.day, event, what),
        distinct_id: about.install,
        timestamp: `${about.day}T12:00:00.000Z`,
        options: { process_person_profile: false, disable_skew_correction: true },
        properties: {
            version: about.version,
            ...properties,
            // It would be our server's address, but nobody should have to wonder...
            $ip: '0.0.0.0',
            $geoip_disable: true,
        },
    });

    return Promise.all([
        make('install reported', '', {
            computers: about.computers,
            people: about.people,
            nanos: about.nanos,
            runs: about.runs,
            apps: apps.length,
            channels: channels.length,
            requests: sum(models.map(({ requests }) => requests)),
            input_tokens: sum(models.map(({ input_tokens }) => input_tokens)),
            output_tokens: sum(models.map(({ output_tokens }) => output_tokens)),
        }),
        ...apps.map((use) => make('app connected', use.app, { ...use })),
        ...channels.map((channel) => make('channel connected', channel, { channel })),
        ...models.map((use) =>
            make('model used', `${use.provider ?? ''} ${use.model}`, { ...use }),
        ),
        ...errors.map(({ type, place, times }) =>
            make('error counted', `${type} ${place}`, { type, place, times }),
        ),
    ]);
}

/** Whether PostHog took all of them, or never will. Otherwise it's worth trying again. */
export async function send(
    events: Event[],
    token: string,
    ask: typeof fetch = fetch,
): Promise<boolean> {
    const now = new Date().toISOString();
    const response = await ask(ENDPOINT, {
        method: 'POST',
        headers: {
            Authorization: `Bearer ${token}`,
            'Content-Type': 'application/json',
            'User-Agent': 'nanocrew-telemetry/1.0',
            'PostHog-Sdk-Info': 'nanocrew-telemetry/1.0',
            'PostHog-Request-Id': crypto.randomUUID(),
            'PostHog-Attempt': '1',
            'PostHog-Request-Timestamp': now,
        },
        body: JSON.stringify({ created_at: now, batch: events }),
    });

    if (!response.ok) {
        return false;
    }

    const { results } = (await response.json()) as {
        results?: Record<string, { result: string }>;
    };

    return !!results && Object.values(results).every(({ result }) => result !== 'retry');
}
