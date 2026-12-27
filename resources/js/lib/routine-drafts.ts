import { changes } from '@/lib/routines';
import type { RoutineForm } from '@/lib/routines';

/** What someone has typed about a routine and not saved yet. */
export interface RoutineDraft {
    /** Which routine, or a new one. */
    open: number | 'new';
    /** What it said when they started. */
    before: RoutineForm;
    form: RoutineForm;
}

// Kept outside the panel, so a draft survives closing it or a look at another nano...
const drafts = new Map<number, RoutineDraft>();

export function readRoutineDraft(nanoId: number): RoutineDraft | undefined {
    return drafts.get(nanoId);
}

/** Hold on to what they typed, as long as it differs from what's saved. */
export function keepRoutineDraft(nanoId: number, draft: RoutineDraft): void {
    if (Object.keys(changes(draft.before, draft.form)).length > 0) {
        drafts.set(nanoId, draft);
    } else {
        drafts.delete(nanoId);
    }
}

export function forgetRoutineDrafts(): void {
    drafts.clear();
}

export function dropRoutineDraft(nanoId: number): void {
    drafts.delete(nanoId);
}
