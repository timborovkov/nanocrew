import type { Profile } from '@/lib/starters';

/** A nano someone began to make. */
export interface NewNanoDraft {
    profile: Profile;
    /** The starting point they picked. */
    starter: Profile;
    photo?: { file: File; address: string };
}

// Kept outside the page, so a look at something else loses nothing...
let draft: NewNanoDraft | undefined;

export function readNewNano(): NewNanoDraft | undefined {
    return draft;
}

/** Hold on to what they did, as long as it's more than the empty form they started with. */
export function keepNewNano(next: NewNanoDraft, first: Profile): void {
    const isUntouched = JSON.stringify(next.profile) === JSON.stringify(first) && !next.photo;

    draft = isUntouched ? undefined : next;
}

export function forgetNewNano(): void {
    draft = undefined;
}
