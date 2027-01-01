import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import ActiveSwitch from '@/components/routines/ActiveSwitch';
import LeaveButton from '@/components/routines/LeaveButton';
import RunButton from '@/components/routines/RunButton';
import RunHistory from '@/components/routines/RunHistory';
import { Label } from '@/components/ui/label';
import { currentRun, summarise, takesEvents } from '@/lib/routines';
import { reveal } from '@/lib/reveal';
import { ifOffline, inBackground } from '@/lib/saves';
import type { ApprovalMode, Nano, Routine } from '@/lib/types';

interface Props {
    nano: Nano;
    routine: Routine;
    owner: string;
    onClose: () => void;
}

/** A routine that works for someone else. To change or start it, someone has to take it over. */
export default function OthersRoutine({ nano, routine, owner, onClose }: Props) {
    const [error, setError] = useState<string>();
    const { accountApprovalMode } = usePage<{ accountApprovalMode: ApprovalMode }>().props;
    const visit = {
        ...inBackground,
        ...ifOffline(setError),
        onStart: () => setError(undefined),
    };

    return (
        <div className="space-y-6 p-4">
            <LeaveButton unsaved={false} onLeave={onClose} />
            <div className="flex min-h-8 items-center gap-2">
                <Label className="mr-auto">
                    <ActiveSwitch routine={routine} onError={setError} />
                    Active
                </Label>
                {currentRun(routine) && <RunButton routine={routine} labelled onError={setError} />}
            </div>
            <section className="space-y-3 rounded-xl border bg-card p-3">
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    This is for {owner}. It uses their accounts, and its times are in their
                    timezone. Take it over to change it or start it.
                </p>
                <ConfirmButton
                    variant="outline"
                    label="Take over"
                    title={`Take over “${routine.name}”?`}
                    action="Take over"
                    size="sm"
                    onConfirm={() => router.post(`/routines/${routine.id}/owner`, {}, visit)}
                >
                    From then on it uses your accounts, your model and your rules, and its times are
                    in your timezone.
                    {takesEvents(routine) && ' Its webhook and GitHub addresses stop working.'}
                </ConfirmButton>
            </section>
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
            <div className="space-y-1 wrap-anywhere">
                <h3 className="text-body font-medium">{reveal(routine.name)}</h3>
                <p className="text-body-sm text-muted-foreground">{summarise(routine)}</p>
                <p className="text-body whitespace-pre-wrap">{reveal(routine.instruction)}</p>
                {routine.check && (
                    <p className="text-body-sm whitespace-pre-wrap">
                        This command looks first whether there’s anything to do:{' '}
                        <code className="font-mono">{reveal(routine.check)}</code>
                    </p>
                )}
                {routine.only_when.length > 0 && (
                    <p className="text-body-sm whitespace-pre-wrap">
                        Only when an event contains: {reveal(routine.only_when.join(', '))}
                    </p>
                )}
            </div>
            <RunHistory routine={routine} mode={nano.approval_mode ?? accountApprovalMode} />
            <div className="flex flex-wrap gap-2">
                <ConfirmButton
                    label="Delete routine"
                    title={`Delete “${routine.name}”?`}
                    action="Delete routine"
                    onConfirm={() =>
                        router.delete(`/routines/${routine.id}`, { ...visit, onSuccess: onClose })
                    }
                >
                    It won’t run again. What it said in the chat stays.
                </ConfirmButton>
            </div>
        </div>
    );
}
