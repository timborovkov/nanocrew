import { describeWhen } from '@/lib/schedules';
import type { Routine, RoutineRun, When } from '@/lib/types';

export interface RoutineForm {
    name: string;
    instruction: string;
    when: When;
}

/** The run a routine is on, or that waits for its turn. */
export function currentRun({ runs }: Routine): RoutineRun | undefined {
    return runs.find(({ status }) => ['queued', 'running', 'waiting'].includes(status));
}

/** The line under a routine's name. */
export function summarise(routine: Routine): string {
    if (routine.gave_up) {
        return 'Paused after 5 failed runs in a row';
    }

    const { kind } = routine.when;

    if (kind === 'manual') {
        return routine.webhook_id ? 'When its webhook is called' : 'Only when you start it';
    }

    const when = describeWhen(routine.when);

    return routine.webhook_id ? `${when}, or by webhook` : when;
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

    return changed;
}

export const RUN_STATES: Record<RoutineRun['status'], string> = {
    queued: 'Waiting for its turn',
    running: 'Running',
    waiting: 'Needs your OK',
    completed: 'Done',
    failed: 'Failed',
    stopped: 'Stopped',
};
