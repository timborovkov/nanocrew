// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { usePage } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import ActiveSwitch from '@/components/routines/ActiveSwitch';
import RunButton from '@/components/routines/RunButton';
import { Button } from '@/components/ui/button';
import { currentRun, RUN_STATES, summarise } from '@/lib/routines';
import { reveal } from '@/lib/reveal';
import { dateAndTime } from '@/lib/time';
import type { Nano, Routine, SharedProps } from '@/lib/types';

interface Props {
    nano: Nano;
    routines: Routine[];
    onOpen: (id: number) => void;
    onCreate: () => void;
}

export default function RoutineList({ nano, routines, onOpen, onCreate }: Props) {
    const archived = nano.archived_at !== null;

    return (
        <div className="space-y-4 p-4">
            <p className="text-body-sm text-muted-foreground">
                {archived
                    ? `Nothing runs while ${nano.name} is archived.`
                    : `What ${nano.name} does by itself. You can also ask for one in the chat.`}
            </p>
            <Button variant="secondary" onClick={onCreate}>
                <PlusIcon /> New routine
            </Button>
            {routines.length === 0 ? (
                <p className="py-6 text-center text-body text-muted-foreground">No routines yet.</p>
            ) : (
                <ul className="space-y-2">
                    {routines.map((routine) => (
                        <Row
                            key={routine.id}
                            routine={routine}
                            archived={archived}
                            onOpen={() => onOpen(routine.id)}
                        />
                    ))}
                </ul>
            )}
        </div>
    );
}

interface RowProps {
    routine: Routine;
    archived: boolean;
    onOpen: () => void;
}

function Row({ routine, archived, onOpen }: RowProps) {
    const { timezone } = usePage<SharedProps>().props;
    const [error, setError] = useState<string>();
    const going = currentRun(routine);

    return (
        <li className="rounded-xl border bg-card p-3">
            <div className="flex items-center gap-2">
                <button
                    type="button"
                    className="min-w-0 flex-1 rounded-md text-left outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
                    onClick={onOpen}
                >
                    <span className="block truncate text-body font-medium">
                        {reveal(routine.name)}
                    </span>
                    <span className="block text-label text-muted-foreground">
                        {summarise(routine)}
                    </span>
                    <span className="block text-label text-muted-foreground">
                        {going ? RUN_STATES[going.status] : whatIsNext(routine, timezone)}
                    </span>
                    {routine.owner && (
                        <span className="block text-label wrap-anywhere text-muted-foreground">
                            For {routine.owner}
                        </span>
                    )}
                    {routine.unchecked && (
                        <span className="block text-label text-warning">
                            Not checked.{' '}
                            {routine.by_nano
                                ? 'Written after reading something from outside.'
                                : 'Written by someone else.'}
                        </span>
                    )}
                </button>
                <RunButton
                    routine={routine}
                    disabled={archived || routine.owner !== null}
                    onError={setError}
                />
                <ActiveSwitch routine={routine} onError={setError} />
            </div>
            {error && (
                <p role="alert" className="mt-2 text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </li>
    );
}

function whatIsNext(
    { active, over, next_run_at: next }: Routine,
    timezone: string | null,
): string | undefined {
    if (over) {
        return 'Over';
    }

    if (!active) {
        return 'Paused';
    }

    return next ? `Next: ${dateAndTime(next, timezone)}` : undefined;
}
