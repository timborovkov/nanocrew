import type { NewBot } from '@/lib/imports';

/** Everything that could go in a nano's file. */
export interface Draft extends NewBot {
    had_hidden: boolean;
    /** Whether someone else wrote some of its profile. */
    by_others: boolean;
    /** Stands for all of it. */
    seen: string;
}

/** What someone ticked, in the draft they were looking at. */
export interface Picked {
    seen: string;
    ids: ReadonlySet<string>;
}

const NOTHING: ReadonlySet<string> = new Set();

/** The IDs go by order, so in another draft they'd mean something nobody looked at. */
export function pickedIn({ seen }: Draft, picked: Picked | undefined): ReadonlySet<string> {
    return picked?.seen === seen ? picked.ids : NOTHING;
}
