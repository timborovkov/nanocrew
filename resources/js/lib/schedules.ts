import type { When, WhenKind } from '@/lib/types';

/** How many schedules one routine can have. */
export const MAX_SCHEDULES = 5;

export const KINDS: { value: WhenKind; label: string }[] = [
    { value: 'hourly', label: 'Every hour' },
    { value: 'daily', label: 'Every day' },
    { value: 'weekdays', label: 'Weekdays' },
    { value: 'weekly', label: 'Every week' },
    { value: 'monthly', label: 'Every month' },
    { value: 'interval', label: 'Every so often' },
    { value: 'once', label: 'Once' },
    { value: 'cron', label: 'Cron expression' },
];

export const WEEKDAYS = [
    'Monday',
    'Tuesday',
    'Wednesday',
    'Thursday',
    'Friday',
    'Saturday',
    'Sunday',
].map((label, index) => ({ value: index + 1, label }));

export const UNITS = [
    { value: 'minutes', label: 'minutes', minutes: 1 },
    { value: 'hours', label: 'hours', minutes: 60 },
    { value: 'days', label: 'days', minutes: 60 * 24 },
] as const;

export type Unit = (typeof UNITS)[number]['value'];

const EMPTY: Omit<When, 'kind'> = {
    minute: null,
    time: null,
    weekday: null,
    day: null,
    minutes: null,
    cron: null,
    at: null,
};

/** A schedule of another kind, with something sensible in the fields it needs. */
export function switchTo(kind: WhenKind, before: When): When {
    const time = before.time ?? '09:00';

    switch (kind) {
        case 'manual':
        case 'once':
            return { ...EMPTY, kind };
        case 'hourly':
            return { ...EMPTY, kind, minute: 0 };
        case 'daily':
        case 'weekdays':
            return { ...EMPTY, kind, time };
        case 'weekly':
            return { ...EMPTY, kind, time, weekday: 1 };
        case 'monthly':
            return { ...EMPTY, kind, time, day: 1 };
        case 'interval':
            return { ...EMPTY, kind, minutes: 60 };
        case 'cron':
            return { ...EMPTY, kind, cron: '0 9 * * 1-5' };
    }
}

export const NEW_WHEN = switchTo('daily', { ...EMPTY, kind: 'daily' });

/** An interval in the largest unit that fits it. */
export function splitMinutes(minutes: number): { amount: number; unit: Unit } {
    const unit = UNITS.findLast((option) => minutes % option.minutes === 0) ?? UNITS[0];

    return { amount: minutes / unit.minutes, unit: unit.value };
}

export function inMinutes(amount: number, unit: Unit): number {
    return amount * (UNITS.find(({ value }) => value === unit)?.minutes ?? 1);
}

/** A schedule in words. A model may have written it, so it can be anything. */
export function describeWhen(value: unknown, locale?: string): string {
    const when = (typeof value === 'object' && value !== null ? value : {}) as Record<
        string,
        unknown
    >;
    const time = clock(when.time, locale);

    switch (when.kind) {
        case 'manual':
            return 'Only when started';
        case 'hourly':
            return when.minute === 0 ? 'Every hour' : `Every hour, at minute ${show(when.minute)}`;
        case 'daily':
            return `Every day at ${time}`;
        case 'weekdays':
            return `Weekdays at ${time}`;
        case 'weekly': {
            const day = WEEKDAYS.find((option) => option.value === when.weekday);

            return `Every ${day?.label ?? `day ${show(when.weekday)}`} at ${time}`;
        }
        case 'monthly':
            return `Every month on day ${show(when.day)} at ${time}`;
        case 'interval':
            return typeof when.minutes === 'number'
                ? `Every ${span(when.minutes)}`
                : `Every ${show(when.minutes)} minutes`;
        case 'cron':
            return `Cron: ${show(when.cron)}`;
        case 'once':
            return when.in_minutes === undefined || when.in_minutes === null
                ? `Once, on ${moment(when.at, locale)}`
                : `Once, in ${show(when.in_minutes)} minutes`;
        default:
            return `When: ${JSON.stringify(value) ?? '?'}`;
    }
}

/** All schedules of a routine, one per line. A nano may also have written only one. */
export function describeSchedules(value: unknown, locale?: string): string {
    if (!Array.isArray(value)) {
        return describeWhen(value, locale);
    }

    return value.length === 0
        ? 'Only when started'
        : value.map((when) => describeWhen(when, locale)).join('\n');
}

function span(minutes: number): string {
    const { amount, unit } = splitMinutes(minutes);

    return amount === 1 ? unit.slice(0, -1) : `${amount} ${unit}`;
}

function clock(time: unknown, locale?: string): string {
    const date = new Date(`2000-01-01T${show(time)}`);

    return Number.isNaN(date.getTime())
        ? show(time)
        : date.toLocaleTimeString(locale, { hour: 'numeric', minute: '2-digit' });
}

/** A date and time without a zone, as it's written, whatever zone this browser is in. */
export function moment(at: unknown, locale?: string): string {
    const date = new Date(show(at));

    return Number.isNaN(date.getTime())
        ? show(at)
        : date.toLocaleString(locale, { dateStyle: 'medium', timeStyle: 'short' });
}

function show(value: unknown): string {
    return typeof value === 'string' || typeof value === 'number' ? String(value) : '?';
}
