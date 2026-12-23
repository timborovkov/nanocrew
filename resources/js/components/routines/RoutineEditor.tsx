import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import ActiveSwitch from '@/components/routines/ActiveSwitch';
import GithubCard from '@/components/routines/GithubCard';
import LeaveButton from '@/components/routines/LeaveButton';
import RoutineFields from '@/components/routines/RoutineFields';
import RunButton from '@/components/routines/RunButton';
import RunHistory from '@/components/routines/RunHistory';
import SkippedEvents from '@/components/routines/SkippedEvents';
import UncheckedRoutine from '@/components/routines/UncheckedRoutine';
import WebhookCard from '@/components/routines/WebhookCard';
import { Label } from '@/components/ui/label';
import { dropRoutineDraft } from '@/lib/routine-drafts';
import { currentRun, isUnchecked, RUN_STATES, runMode, summarise } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { ApprovalMode, Nano, Routine } from '@/lib/types';
import { useRoutineForm } from '@/lib/use-routine-form';

interface Props {
    nano: Nano;
    /** Empty for a new one. */
    routine?: Routine;
    onClose: () => void;
}

/** One routine: how it's doing, what it does and when, and what can start it. */
export default function RoutineEditor({ nano, routine, onClose }: Props) {
    const draft = useRoutineForm(nano.id, routine);
    const { accountApprovalMode } = usePage<{ accountApprovalMode: ApprovalMode }>().props;
    const mode = runMode(nano.approval_mode ?? accountApprovalMode, routine);
    const isArchived = nano.archived_at !== null;
    const isChanged = Object.keys(draft.changed).length > 0;

    function leave() {
        dropRoutineDraft(nano.id);
        onClose();
    }

    return (
        <div
            // Takes the focus when the button that had it goes away...
            tabIndex={-1}
            data-routine-editor
            className="space-y-6 p-4 outline-none focus-visible:inset-ring-3 focus-visible:inset-ring-ring/50"
        >
            <LeaveButton unsaved={isChanged} onLeave={leave} />
            {routine && <State routine={routine} canRun={!isChanged && !isArchived} />}
            {isUnchecked(routine) && <UncheckedRoutine routine={routine} mode={mode} />}
            <RoutineFields
                nano={nano}
                routine={routine}
                draft={draft}
                canSave={!routine || isChanged}
                onSaved={leave}
            />
            {routine && (
                <>
                    <WebhookCard routine={routine} archived={isArchived} />
                    <GithubCard routine={routine} archived={isArchived} />
                    <RunHistory routine={routine} mode={mode} />
                    <SkippedEvents events={routine.skipped} />
                    <DeleteRoutine routine={routine} onDeleted={leave} />
                </>
            )}
        </div>
    );
}

/** Whether it's on, and what it's doing right now. */
function State({ routine, canRun }: { routine: Routine; canRun: boolean }) {
    const [problem, setProblem] = useState<string>();
    const run = currentRun(routine);

    return (
        <section aria-label="Status" className="space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                <Label>
                    <ActiveSwitch routine={routine} onError={setProblem} />
                    Active
                </Label>
                <div className="flex items-center gap-2">
                    {run && (
                        <span role="status" className="text-label text-muted-foreground">
                            {RUN_STATES[run.status]}
                        </span>
                    )}
                    <RunButton labelled routine={routine} disabled={!canRun} onError={setProblem} />
                </div>
            </div>
            {routine.gave_up && <p className="text-body-sm text-warning">{summarise(routine)}</p>}
            <Problem text={problem} />
        </section>
    );
}

function DeleteRoutine({ routine, onDeleted }: { routine: Routine; onDeleted: () => void }) {
    const [problem, setProblem] = useState<string>();

    function remove() {
        router.delete(`/routines/${routine.id}`, {
            ...inBackground,
            ...ifOffline(setProblem),
            onStart: () => setProblem(undefined),
            onSuccess: onDeleted,
        });
    }

    return (
        <div className="space-y-2">
            <Problem text={problem} />
            <ConfirmButton
                label="Delete routine"
                title={`Delete “${routine.name}”?`}
                action="Delete routine"
                onConfirm={remove}
            >
                It won’t run again. What it said in the chat stays.
            </ConfirmButton>
        </div>
    );
}
