export type LogView = 'mine' | 'space' | 'install';

/** One line of the log. The server already left out what whoever reads it may not see. */
export interface LogEntry {
    id: number;
    at: string;
    /** The run it was in, if a nano did it. */
    run: number | null;
    text: string;
    /** What it was about, by name. */
    things: string[];
    site: string | null;
    detail: string | null;
    decision: string | null;
    refused: boolean;
    /** Where the chat is that it happened in. */
    chat: string | null;
}

export interface LogFilter {
    area: string | null;
    nano: number | null;
    person: number | null;
    decision: string | null;
    from: string | null;
    to: string | null;
}

export interface Log {
    view: LogView;
    views: LogView[];
    entries: LogEntry[];
    has_more: boolean;
    /** Only what came before this entry is shown, if someone went further back. */
    before: number | null;
    filter: LogFilter;
    people: { id: number; name: string }[];
    nanos: { id: number; name: string }[];
}

export const NO_FILTER: LogFilter = {
    area: null,
    nano: null,
    person: null,
    decision: null,
    from: null,
    to: null,
};

/** What goes into the address, without what isn't chosen. */
export function queryOf(
    view: LogView,
    filter: LogFilter,
    before?: number,
): Record<string, string | number> {
    const all = { view, ...filter, before: before ?? null };

    return Object.fromEntries(
        Object.entries(all).filter(([, value]) => value !== null && value !== ''),
    ) as Record<string, string | number>;
}

/** The same kind of thing several times in a row, in one run, as one line that opens. The newest comes first. */
export function folded(entries: LogEntry[]): LogEntry[][] {
    const folds: LogEntry[][] = [];

    for (const entry of entries) {
        const last = folds.at(-1);

        if (last?.[0] && isLike(last[0], entry)) {
            last.push(entry);
        } else {
            folds.push([entry]);
        }
    }

    return folds;
}

function isLike(one: LogEntry, other: LogEntry): boolean {
    return (
        one.run !== null &&
        one.run === other.run &&
        one.text === other.text &&
        one.decision === other.decision &&
        dayOf(one.at) === dayOf(other.at)
    );
}

/** Each day's lines, with the newest day first. */
export function byDay(entries: LogEntry[]): { day: string; folds: LogEntry[][] }[] {
    const days: { day: string; folds: LogEntry[][] }[] = [];

    for (const fold of folded(entries)) {
        const day = dayOf(fold[0]?.at ?? '');
        const last = days.at(-1);

        if (last?.day === day) {
            last.folds.push(fold);
        } else {
            days.push({ day, folds: [fold] });
        }
    }

    return days;
}

function dayOf(at: string): string {
    return new Date(at).toLocaleDateString([], {
        weekday: 'long',
        day: 'numeric',
        month: 'long',
        year: 'numeric',
    });
}

/** What's beside the text of a line: what it was about, where, and which one. */
export function detailsOf({ things, site, detail }: LogEntry): string[] {
    return [...things, site, detail].filter((part): part is string => Boolean(part));
}
