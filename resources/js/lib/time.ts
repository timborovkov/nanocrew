/** A short time for a list: the clock today, the weekday this week, otherwise the date. */
export function shortTime(iso: string, now = new Date()): string {
    const date = new Date(iso);

    if (date.toDateString() === now.toDateString()) {
        return date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' });
    }

    const days = (now.getTime() - date.getTime()) / 86_400_000;

    return date.toLocaleDateString(
        [],
        days < 6 ? { weekday: 'short' } : { day: 'numeric', month: 'short' },
    );
}

/** A day, for something a few days away. */
export function shortDate(iso: string): string {
    return new Date(iso).toLocaleDateString([], { day: 'numeric', month: 'long' });
}

/** A date and time in full, but without the year, by the clock routines go by. */
export function dateAndTime(iso: string, timezone: string | null): string {
    const timeZone = timezone ?? 'UTC';

    return new Date(iso).toLocaleString([], {
        // The server may know a timezone that this browser doesn't...
        timeZone: isKnown(timeZone) ? timeZone : undefined,
        weekday: 'short',
        day: 'numeric',
        month: 'short',
        hour: 'numeric',
        minute: '2-digit',
    });
}

function isKnown(timeZone: string): boolean {
    try {
        return Boolean(new Intl.DateTimeFormat([], { timeZone }));
    } catch {
        return false;
    }
}
