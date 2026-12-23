import type { Card, Chart } from '@/lib/pages';
import { reveal } from '@/lib/reveal';

export type FieldKind = 'text' | 'number' | 'money' | 'date' | 'yes_no' | 'choice' | 'link';

export interface ListField {
    /** Such as `f3`. It stays the same when the name changes. */
    id: string;
    name: string;
    kind: FieldKind;
    choices: string[];
    currency: string | null;
    /** For a link: the list it leads to, and the ones that the records on screen lead to. */
    list: number | null;
    options: LinkOption[];
}

/** A record that a link can lead to. */
export interface LinkOption {
    id: number;
    title: string;
}

/** By the ids of fields, the way someone would type them. An empty one isn't there. */
export type Values = Record<string, string>;

export interface ListRecord {
    id: number;
    version: number;
    title: string;
    values: Values;
}

export type Can = 'add' | 'change' | 'delete';

export interface Figure {
    label: string;
    value: number | null;
    currency: string | null;
}

export interface Breakdown extends Pick<Chart, 'chart' | 'labels' | 'series'> {
    currency: string | null;
    /** Whether the labels are months, such as 2026-03. */
    months: boolean;
}

/** What's in one part of a page that shows a list. The server decides all of it. */
export interface ListView {
    /** Which block of the page it is, counted from zero. */
    block: number;
    list: { id: number; name: string } | null;
    /** Every list it reads. It stays the same until one of these changes. */
    reads: number[];
    fields: ListField[];
    can: Can[];
    records: ListRecord[];
    found: number;
    total: number;
    totals: Figure[];
    breakdown: Breakdown | null;
}

/** Which part of which version of a page someone is using. The server checks what they may do there. */
export interface Spot {
    page: number;
    revision: number;
    block: number;
}

/** The lists on the page that's open. */
export interface PageLists {
    page: number;
    revision: number;
    views: ListView[];
}

/** What a page reads again once someone saved something in a list on it. */
export const RECORD_PROPS = ['views'];

/** What someone is looking for, by block. The server reads it from the page's address. */
export type Looks = Record<string, { find?: string; most?: number }>;

/** Read what the address says now. Anyone can write anything there. */
export function readLooks(url: string): Looks {
    try {
        const looks: unknown = JSON.parse(
            new URL(url, 'http://localhost').searchParams.get('looks') ?? '{}',
        );

        return typeof looks === 'object' && looks !== null ? (looks as Looks) : {};
    } catch {
        return {};
    }
}

/** A value for reading, by the customs of whoever looks. */
export function shownValue(field: ListField, value: string | undefined): string {
    if (!value) {
        return '';
    }

    switch (field.kind) {
        case 'number':
            return Number(value).toLocaleString([], { maximumFractionDigits: 10 });
        case 'money':
            return money(Number(value), field.currency);
        case 'date':
            // Without a time it would be midnight in London, which is the day before in New York...
            return new Date(`${value}T00:00:00`).toLocaleDateString([], { dateStyle: 'medium' });
        case 'yes_no':
            return value === 'yes' ? 'Yes' : 'No';
        case 'link':
            return reveal(field.options.find(({ id }) => String(id) === value)?.title ?? 'Deleted');
        default:
            return reveal(value);
    }
}

export function money(value: number, currency: string | null): string {
    return currency
        ? value.toLocaleString([], { style: 'currency', currency })
        : value.toLocaleString();
}

export function isCountable({ kind }: ListField): boolean {
    return kind === 'number' || kind === 'money';
}

/** What someone can pick for a link: the ones that can be picked, and the one it leads to already. */
export function picksOf(
    field: ListField,
    all: Record<string, LinkOption[]> | undefined,
): LinkOption[] {
    const picks = (field.list !== null && all?.[field.list]) || [];
    const known = new Set(picks.map(({ id }) => id));

    return [...field.options.filter(({ id }) => !known.has(id)), ...picks];
}

/** Only what someone changed, so a save says nothing about the rest. */
export function changed(edits: Values, values: Values): Values {
    return Object.fromEntries(
        Object.entries(edits).filter(([field, value]) => value.trim() !== (values[field] ?? '')),
    );
}

/** The fields someone is changing that somebody else changed first. */
export function clashes(edits: Values, seen: Values, now: Values): Set<string> {
    return new Set(
        Object.keys(edits).filter(
            (field) =>
                (seen[field] ?? '') !== (now[field] ?? '') &&
                edits[field]?.trim() !== (now[field] ?? ''),
        ),
    );
}

/** Errors by field, from the names that the server gives them. */
export function fieldErrors(errors: Record<string, string>): Record<string, string> {
    return Object.fromEntries(
        Object.entries(errors).flatMap(([name, error]) =>
            name.startsWith('values.') ? [[name.slice('values.'.length), error]] : [],
        ),
    );
}

/** What's wrong with the whole of it. */
export function problemOf(errors: Record<string, string>): string | undefined {
    return Object.entries(errors).find(([name]) => !name.startsWith('values.'))?.[1];
}

export function figureCards(totals: Figure[]): Card[] {
    return totals.map(({ label, value, currency }) => ({
        label: reveal(label),
        value:
            value === null
                ? '–'
                : currency
                  ? money(value, currency)
                  : value.toLocaleString([], { maximumFractionDigits: 2 }),
        note: null,
        tone: null,
    }));
}

/** A breakdown as a chart that `PageChart` draws. */
export function asChart(title: string | null, breakdown: Breakdown): Chart {
    const { chart, labels, series, currency, months } = breakdown;

    return {
        kind: 'chart',
        title,
        chart,
        unit: currency && signOf(currency),
        labels: labels.map((label) => (months ? monthName(label) : reveal(label))),
        series: series.map((one) => ({ ...one, name: reveal(one.name) })),
    };
}

/** The sign of the largest currencies, which goes in front. Others keep their three letters. */
function signOf(currency: string): string {
    return { EUR: '€', USD: '$', GBP: '£' }[currency] ?? currency;
}

function monthName(month: string): string {
    return new Date(`${month}-01T00:00:00`).toLocaleDateString([], {
        month: 'short',
        year: 'numeric',
    });
}

export interface Column {
    /** Nothing for records without a choice. */
    choice: string;
    records: ListRecord[];
}

/** The columns of a board. Choices that were taken away stay for as long as a record has one. */
export function columnsOf(field: ListField, records: ListRecord[]): Column[] {
    const used = new Set(records.map(({ values }) => values[field.id] ?? ''));
    const known = new Set(field.choices);
    const gone = [...used].filter((choice) => choice && !known.has(choice));
    const choices = [...(used.has('') ? [''] : []), ...field.choices, ...gone];

    return choices.map((choice) => ({
        choice,
        records: records.filter(({ values }) => (values[field.id] ?? '') === choice),
    }));
}

/** A key for a form that no other one has. `randomUUID` isn't there without HTTPS. */
export function formKey(): string {
    return [...crypto.getRandomValues(new Uint8Array(16))]
        .map((byte) => byte.toString(16).padStart(2, '0'))
        .join('');
}
