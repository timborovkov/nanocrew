import { useState } from 'react';

import { keepRoutineDraft, readRoutineDraft } from '@/lib/routine-drafts';
import type { RoutineDraft } from '@/lib/routine-drafts';
import { changes } from '@/lib/routines';
import type { RoutineForm } from '@/lib/routines';
import { NEW_WHEN } from '@/lib/schedules';
import type { Routine } from '@/lib/types';

/** What someone is typing about a routine, which picks up where they left it. */
export function useRoutineForm(nanoId: number, routine: Routine | undefined) {
    const open: RoutineDraft['open'] = routine?.id ?? 'new';
    // What it said when they started. Only what they change from there is sent...
    const [{ before, form }, setDraft] = useState<RoutineDraft>(() => {
        const kept = readRoutineDraft(nanoId);
        const before = asForm(routine);

        return kept?.open === open ? kept : { open, before, form: before };
    });

    function update(part: Partial<RoutineForm>) {
        const draft: RoutineDraft = { open, before, form: { ...form, ...part } };

        setDraft(draft);
        keepRoutineDraft(nanoId, draft);
    }

    return { form, changed: changes(before, form), update };
}

function asForm(routine: Routine | undefined): RoutineForm {
    const { name, instruction, when, only_when, check, wait_until, to_telegram } = routine ?? {
        name: '',
        instruction: '',
        when: [NEW_WHEN],
        only_when: [],
        check: null,
        wait_until: null,
        to_telegram: false,
    };

    return {
        name,
        instruction,
        when,
        only_when,
        check: check ?? '',
        wait_until: wait_until ?? '',
        to_telegram,
    };
}
