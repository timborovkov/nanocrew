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

/** Only what was changed, so saving never puts back an old copy of the rest. */
export function changes(before: RoutineForm, after: RoutineForm): Partial<RoutineForm> {
    const changed: Partial<RoutineForm> = {};

    if (after.name !== before.name) {
        changed.name = after.name;
    }

    if (after.instruction !== before.instruction) {
        changed.instruction = after.instruction;
    }

    if (JSON.stringify(after.when) !== JSON.stringify(before.when)) {
        changed.when = after.when;
    }

    // Someone who types leaves empty lines behind...
    const words = after.only_when.filter((word) => word.trim() !== '');

    if (JSON.stringify(words) !== JSON.stringify(before.only_when)) {
        changed.only_when = words;
    }

    if (after.check.trim() !== before.check) {
        changed.check = after.check;
    }

    if (after.wait_until !== before.wait_until) {
        changed.wait_until = after.wait_until;
    }

    if (after.to_telegram !== before.to_telegram) {
        changed.to_telegram = after.to_telegram;
    }

    return changed;
}
