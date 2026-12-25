import type { Figures, UsageReport } from '@/lib/types';

/** A type and not an interface, so it can be sent as a query. */
export type UsageChoices = { range: string; nano: string; model: string };

/** Stands for no choice. */
export const EVERYTHING = '';

/** What a report covers, as the choices that lead to it. */
export function choicesOf({ range, nano, model }: Pick<UsageReport, 'range' | 'nano' | 'model'>) {
    return { range, nano: nano?.toString() ?? EVERYTHING, model: model ?? EVERYTHING };
}

/** Whether this report answers these choices, and not older ones. */
export function answers(report: Parameters<typeof choicesOf>[0], shown: UsageChoices): boolean {
    const { range, nano, model } = choicesOf(report);

    return range === shown.range && nano === shown.nano && model === shown.model;
}

const DAY = 86_400_000;
/** More days than this are shown by month. */
const MOST_DAYS = 62;

const compact = new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 1 });
const dollars = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' });

export function count(value: number): string {
    return compact.format(value);
}

export function money(value: number): string {
    return value > 0 && value < 0.01 ? '<$0.01' : dollars.format(value);
}

export function tokens(figures: Figures): number {
    return figures.input_tokens + figures.output_tokens;
}

/** What a model read. One that listened got minutes of sound instead of tokens, and one that spoke got letters. */
export function input({ input_tokens, seconds, characters }: Figures): string {
    if (input_tokens > 0 || seconds + characters === 0) {
        return count(input_tokens);
    }

    return seconds > 0
        ? `${count(Math.max(1, Math.round(seconds / 60)))} min`
        : `${count(characters)} letters`;
}

/** What it cost, with a + when the cost of some calls isn't known. */
export function spend({ cost, unpriced }: Figures): string {
    if (unpriced === 0) {
        return money(cost);
    }

    return cost === 0 ? '—' : `${dollars.format(cost)}+`;
}

export interface Bar {
    key: string;
    label: string;
    tokens: number;
    spend: string;
    /** In percent of the tallest one. */
    height: number;
}

/** Which bar a key goes to from this one. */
export function barAfter(key: string, index: number, count: number): number {
    switch (key) {
        case 'ArrowLeft':
            return Math.max(0, index - 1);
        case 'ArrowRight':
            return Math.min(count - 1, index + 1);
        case 'Home':
            return 0;
        case 'End':
            return count - 1;
        default:
            return index;
    }
}

/** One bar for each day, or for each month of a long history, with the empty ones in between. */
export function bars({ from, to, days }: Pick<UsageReport, 'from' | 'to' | 'days'>): Bar[] {
    const first = from ?? days[0]?.date;

    if (!first || days.length === 0) {
        return [];
    }

    const start = Date.parse(first);
    const dates = Array.from({ length: Math.round((Date.parse(to) - start) / DAY) + 1 }, (_, day) =>
        new Date(start + day * DAY).toISOString().slice(0, 10),
    );
    const byMonth = dates.length > MOST_DAYS;
    const periods = new Map<string, Figures>();

    for (const date of dates) {
        periods.set(byMonth ? date.slice(0, 7) : date, NOTHING);
    }

    for (const day of days) {
        const key = byMonth ? day.date.slice(0, 7) : day.date;

        periods.set(key, plus(periods.get(key) ?? NOTHING, day));
    }

    const tallest = Math.max(1, ...Array.from(periods.values(), tokens));

    return Array.from(periods, ([key, figures]) => {
        const used = tokens(figures);

        return {
            key,
            label: periodName(key, byMonth),
            tokens: used,
            spend: spend(figures),
            // A quiet day should still show next to a busy one...
            height: used === 0 ? 0 : Math.max(4, Math.round((used / tallest) * 100)),
        };
    });
}

const NOTHING: Figures = {
    calls: 0,
    input_tokens: 0,
    cached_tokens: 0,
    output_tokens: 0,
    cost: 0,
    plan_value: 0,
    unpriced: 0,
    seconds: 0,
    characters: 0,
};

function plus(a: Figures, b: Figures): Figures {
    return {
        calls: a.calls + b.calls,
        input_tokens: a.input_tokens + b.input_tokens,
        cached_tokens: a.cached_tokens + b.cached_tokens,
        output_tokens: a.output_tokens + b.output_tokens,
        cost: a.cost + b.cost,
        plan_value: a.plan_value + b.plan_value,
        unpriced: a.unpriced + b.unpriced,
        seconds: a.seconds + b.seconds,
        characters: a.characters + b.characters,
    };
}

function periodName(key: string, byMonth: boolean): string {
    return new Date(key).toLocaleDateString('en-US', {
        timeZone: 'UTC',
        month: 'short',
        ...(byMonth ? { year: 'numeric' } : { day: 'numeric' }),
    });
}
