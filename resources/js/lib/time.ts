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
