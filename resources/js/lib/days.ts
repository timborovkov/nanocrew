const DAY = 24 * 60 * 60 * 1000;

interface Timed {
    kind: string;
    key: string;
    at?: string;
}

/** What to put above the first message of each day, by the message's key: “Today 9:41 AM”. */
export function dayHeadings(entries: (Timed | undefined)[], now = new Date()): Map<string, string> {
    // Tool calls and a reply that's still being written have no time...
    const timed = entries.flatMap((entry) =>
        entry?.kind === 'said' && entry.at ? [{ key: entry.key, at: new Date(entry.at) }] : [],
    );

    return new Map(
        timed
            .filter(({ at }, index) => midnight(at) !== midnight(timed[index - 1]?.at))
            .map(({ key, at }) => [key, `${nameOf(at, now)} ${clock(at)}`]),
    );
}

function nameOf(date: Date, now: Date): string {
    // Rounded, because a day the clocks change on isn't 24 hours long...
    const ago = Math.round(((midnight(now) ?? 0) - (midnight(date) ?? 0)) / DAY);

    if (ago === 0 || ago === 1) {
        return ago === 0 ? 'Today' : 'Yesterday';
    }

    if (ago > 1 && ago < 7) {
        return date.toLocaleDateString([], { weekday: 'long' });
    }

    const isThisYear = date.getFullYear() === now.getFullYear();

    return date.toLocaleDateString([], {
        day: 'numeric',
        month: 'long',
        year: isThisYear ? undefined : 'numeric',
    });
}

function midnight(date: Date | undefined): number | undefined {
    return date && new Date(date).setHours(0, 0, 0, 0);
}

function clock(date: Date): string {
    return date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
}
