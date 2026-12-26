const MINUTE = 60_000;

/** Counts in memory how often someone came in the minute that's running, and forgets it after. */
export default class Limiter {
    private readonly counts = new Map<string, number>();
    private minute = 0;

    constructor(private readonly most: number) {}

    allows(who: string, now: Date): boolean {
        const minute = Math.floor(now.getTime() / MINUTE);

        if (minute !== this.minute) {
            this.minute = minute;
            this.counts.clear();
        }

        const count = (this.counts.get(who) ?? 0) + 1;
        this.counts.set(who, count);

        return count <= this.most;
    }
}
