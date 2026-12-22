// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import type { Entry } from '@/lib/types';

/** The heading above each message that is the first of its day, by the message's key. */
export function dayHeadings(entries: Entry[], now = new Date()): Map<string, string> {
    const headings = new Map<string, string>();
    let previous: string | undefined;

    for (const entry of entries) {
        // Commands and unfinished replies have no time, and belong to the message before them...
        if (entry.kind !== 'said' || !entry.at) {
            continue;
        }

        const date = new Date(entry.at);
        const day = date.toDateString();

        if (day !== previous) {
            headings.set(entry.key, dayName(date, now));
            previous = day;
        }
    }

    return headings;
}

function dayName(date: Date, now: Date): string {
    const ago = dayNumber(now) - dayNumber(date);

    if (ago === 0) {
        return 'Today';
    }

    if (ago === 1) {
        return 'Yesterday';
    }

    if (ago > 1 && ago < 7) {
        return date.toLocaleDateString([], { weekday: 'long' });
    }

    return date.toLocaleDateString([], {
        day: 'numeric',
        month: 'long',
        ...(date.getFullYear() === now.getFullYear() ? {} : { year: 'numeric' }),
    });
}

/** Counts whole days on the local calendar, so a clock change doesn't shift one. */
function dayNumber(date: Date): number {
    return Math.round(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86_400_000);
}
