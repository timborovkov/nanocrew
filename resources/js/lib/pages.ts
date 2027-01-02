import type { Kind } from '@/lib/artifacts';
import type { FromOutside } from '@/lib/guests';
import { reveal } from '@/lib/reveal';
import type { Look, ToolUse } from '@/lib/types';

export interface Series {
    name: string;
    values: (number | null)[];
}

export interface Card {
    label: string;
    value: string;
    note: string | null;
    tone: 'good' | 'warning' | 'bad' | null;
}

export interface Chart {
    kind: 'chart';
    title: string | null;
    chart: 'bar' | 'line' | 'share';
    unit: string | null;
    labels: string[];
    series: Series[];
}

/** One part of a page. It's data, and `components/pages` decides how it looks. */
export type Block =
    | { kind: 'text'; text: string }
    | { kind: 'table'; title: string | null; columns: string[]; rows: string[][] }
    | Chart
    | { kind: 'cards'; title: string | null; cards: Card[] }
    | {
          kind: 'picture';
          picture: string;
          width: number;
          height: number;
          alt: string;
          caption: string | null;
      }
    // What's in a list comes apart from the page, in a `ListView`...
    | {
          kind: 'records';
          title: string | null;
          view: 'table' | 'board' | 'form';
          group_by: string | null;
      }
    | { kind: 'totals'; title: string | null }
    | { kind: 'breakdown'; title: string | null }
    /** In place of a list, for whoever only has the link. */
    | { kind: 'private' };

/** An artifact, as the chat and the panel list it. */
export interface ListedPage {
    id: number;
    kind: Kind;
    /** What code is written in. */
    language: string | null;
    title: string;
    pinned: boolean;
    shared: boolean;
    saved_at: string;
    /** Whether another nano made it, so it's only here for its card in the chat. */
    is_others: boolean;
    /**
     * The start of it, if its card is in the chat that's loaded. If it isn't a page, that's a single
     * text: how its source starts, or all of a small drawing.
     */
    preview?: Block[];
}

/** A list of the space, as the panel shows it. */
export interface ListedList {
    id: number;
    name: string;
    records: number;
}

export interface PageLink {
    path: string;
    /** The version it shows, or null if it always shows the newest one. */
    revision: number | null;
}

export interface OwnPage {
    id: number;
    kind: Kind;
    language: string | null;
    title: string;
    pinned: boolean;
    /** The number of the newest version. */
    revision: number;
    link: PageLink | null;
    /** Whether anyone from outside the space can open it. */
    has_guests: boolean;
    /** Who can, and the links that let more people in. Only for whoever decides about that. */
    from_outside: FromOutside | null;
    /** Whether guests read what people say about it from now on. */
    guests_read: boolean;
    /** The other nanos in the space, for whoever decides what they may do with it. */
    nanos: OtherNano[] | null;
}

export type NanoRole = 'viewer' | 'participant' | 'editor';

export interface OtherNano extends Look {
    id: number;
    name: string;
    role: NanoRole;
}

export interface Version {
    number: number;
    /** The one its owner brought back with it. */
    restored_from: number | null;
    saved_at: string;
}

/** The tools that make something new to look at. */
export const MAKING = ['make_page', 'make_artifact'];

const SAVING = new Set([...MAKING, 'change_page', 'change_artifact']);

/** What a call made or changed for its nano's people to look at, once it has. */
export function savedPage(use: ToolUse): number | undefined {
    if (!SAVING.has(use.tool) || use.failed || use.denied) {
        return undefined;
    }

    const value = use.output?.value;
    const page = value && typeof value === 'object' ? (value as { page?: unknown }).page : value;

    return typeof page === 'number' ? page : undefined;
}

/** Pages whose title has every word of a search. */
export function searchPages(pages: ListedPage[], search: string): ListedPage[] {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);

    return pages.filter(({ title }) => words.every((word) => title.toLowerCase().includes(word)));
}

/**
 * A block with the characters that can't be seen spelled out, and what a picture is called. Text
 * keeps its own, because its addresses have to go on working.
 */
export function revealed(block: Block): Block {
    const all = (texts: string[]) => texts.map(reveal);
    const maybe = (text: string | null) => text && reveal(text);

    switch (block.kind) {
        case 'table':
            return {
                ...block,
                title: maybe(block.title),
                columns: all(block.columns),
                rows: block.rows.map(all),
            };
        case 'chart':
            return {
                ...block,
                title: maybe(block.title),
                unit: maybe(block.unit),
                labels: all(block.labels),
                series: block.series.map((one) => ({ ...one, name: reveal(one.name) })),
            };
        case 'cards':
            return {
                ...block,
                title: maybe(block.title),
                cards: block.cards.map((card) => ({
                    ...card,
                    label: reveal(card.label),
                    value: reveal(card.value),
                    note: maybe(card.note),
                })),
            };
        case 'records':
        case 'totals':
        case 'breakdown':
            return { ...block, title: maybe(block.title) };
        case 'picture':
            return { ...block, alt: reveal(block.alt), caption: maybe(block.caption) };
        default:
            return block;
    }
}

/** Longer than this, a title doesn't fit on one line of the chat beside a link. */
const SHORT = 48;

/** A title that fits there. */
export function shortTitle(title: string): string {
    const line = title.replaceAll(/\s+/g, ' ');
    const start = [...line].slice(0, SHORT - 1).join('');

    if ([...line].length <= SHORT) {
        return line;
    }

    // At a word, unless that would leave next to nothing...
    const end = start.lastIndexOf(' ');

    return `${end > SHORT / 2 ? start.slice(0, end) : start}…`;
}

/** A name for a chart that someone hears instead of sees. */
export function chartName({ title, series }: Chart): string {
    return title ?? series.map(({ name }) => name).join(', ');
}

const SIGNS = new Set(['$', '€', '£', '¥']);

/** A number with its unit, short enough for an axis if it's `compact`. */
export function withUnit(value: number, unit: string | null, compact = false): string {
    const size = Math.abs(value);
    const number = new Intl.NumberFormat(undefined, {
        notation: compact && size >= 10_000 ? 'compact' : 'standard',
        maximumFractionDigits: size < 1 ? 4 : 2,
    }).format(size);
    const sign = value < 0 ? '−' : '';

    if (!unit) {
        return sign + number;
    }

    if (SIGNS.has(unit)) {
        return sign + unit + number;
    }

    return unit === '%' ? `${sign}${number}%` : `${sign}${number} ${unit}`;
}

export interface Scale {
    ticks: number[];
    /** How far up the plot a value is, from 0 to 1. */
    at: (value: number) => number;
}

/** Round numbers around the values. Bars start at zero, because their length is what's compared. */
export function scaleOf({ chart, series }: Pick<Chart, 'chart' | 'series'>): Scale {
    const values = series.flatMap((one) => one.values.filter((value) => value !== null));
    const from = chart === 'line' ? values : [0, ...values];
    let low = from.length > 0 ? Math.min(...from) : 0;
    let high = from.length > 0 ? Math.max(...from) : 1;

    // Close enough to zero that leaving it out would only make a change look larger...
    if (low > 0 && low < high / 2) {
        low = 0;
    }

    if (low === high) {
        low = Math.min(low, 0);
        high = high > low ? high : low + 1;
    }

    const step = niceStep((high - low) / 4);
    const first = Math.floor(low / step + 1e-9);
    const last = Math.ceil(high / step - 1e-9);
    const digits = Math.max(0, 1 - Math.floor(Math.log10(step)));
    const ticks = Array.from({ length: last - first + 1 }, (_, index) =>
        Number(((first + index) * step).toFixed(Math.min(digits, 20))),
    );
    const bottom = first * step;
    const span = (last - first) * step;

    return { ticks, at: (value) => (value - bottom) / span };
}

function niceStep(rough: number): number {
    const power = 10 ** Math.floor(Math.log10(rough));
    const rest = rough / power;

    return power * (rest <= 1 ? 1 : rest <= 2 ? 2 : rest <= 5 ? 5 : 10);
}

/** Which labels fit below a chart, evenly spaced from the first one. */
export function labelStep(count: number, room: number): number {
    return Math.max(1, Math.ceil(count / room));
}

export interface BarRoom {
    /** Whether there's room for a gap between the bars. */
    spaced: boolean;
    /** The least a label's bars need, in pixels. */
    group: number;
    /** What all of them need. More than a phone has means that the chart scrolls sideways. */
    total: number;
    scrolls: boolean;
}

export const MIN_BAR = 3;

/** How much room bars need so that every one can be seen. */
export function barRoom(labels: number, series: number): BarRoom {
    const spaced = labels * series <= 40;
    const group = series * MIN_BAR + (spaced ? (series - 1) * 2 : 0);
    const total = labels * (group + 3);

    return { spaced, group, total, scrolls: total > 180 };
}

/** The lines through a series, as SVG paths from 0 to 100. A gap in the values leaves a gap. */
export function linePath(values: (number | null)[], at: Scale['at']): string {
    let pen = 'M';

    return values
        .map((value, index) => {
            if (value === null) {
                pen = 'M';

                return '';
            }

            const x = (((index + 0.5) / values.length) * 100).toFixed(2);
            const point = `${pen}${x} ${((1 - at(value)) * 100).toFixed(2)}`;
            pen = 'L';

            return point;
        })
        .join('');
}

/** Whether a table's column holds numbers, so they line up on the right. */
export function isNumeric(rows: string[][], column: number): boolean {
    const cells = rows.map((row) => row[column]?.trim() ?? '').filter((cell) => cell !== '');

    return (
        cells.some((cell) => /\d/.test(cell)) &&
        cells.every((cell) => /^[-−+]?[$€£¥]?\s?[\d.,\s]+\s?(%|[a-z]{1,3})?$|^[-–—]$/i.test(cell))
    );
}

interface Keyed<T> {
    key: string;
    item: T;
    index: number;
}

/** Items with a key from their names, told apart where a nano used the same one twice. */
export function keyed<T>(items: T[], nameOf: (item: T) => string): Keyed<T>[] {
    const counts = new Map<string, number>();

    return items.map((item, index) => {
        const name = nameOf(item);
        const count = (counts.get(name) ?? 0) + 1;
        counts.set(name, count);

        return { key: `${count} ${name}`, item, index };
    });
}
