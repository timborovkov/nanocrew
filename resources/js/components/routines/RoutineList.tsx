import { usePage } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import ActiveSwitch from '@/components/routines/ActiveSwitch';
import RunButton from '@/components/routines/RunButton';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import { summarise, whatIsNext } from '@/lib/routines';
import type { Nano, Routine, SharedProps } from '@/lib/types';

interface Props {
    nano: Nano;
    routines: Routine[];
    onOpen: (id: number) => void;
    onCreate: () => void;
}

/** All of a nano's routines, with the buttons someone needs most. */
export default function RoutineList({ nano, routines, onOpen, onCreate }: Props) {
    const isArchived = nano.archived_at !== null;

    return (
        <div className="space-y-5 p-4">
            <p className="text-body-sm text-muted-foreground">
                {isArchived
                    ? `Nothing runs while ${nano.name} is archived.`
                    : `What ${nano.name} does by itself. You can also ask for one in the chat.`}
            </p>
            {routines.length > 0 ? (
                <ul className="divide-y border-y">
                    {routines.map((routine) => (
                        <RoutineRow
                            key={routine.id}
                            routine={routine}
                            canRun={!isArchived}
                            onOpen={() => onOpen(routine.id)}
                        />
                    ))}
                </ul>
            ) : (
                <p className="text-body text-muted-foreground">No routines yet.</p>
            )}
            <Button variant="secondary" onClick={onCreate}>
                <PlusIcon /> New routine
            </Button>
        </div>
    );
}

interface RowProps {
    routine: Routine;
    canRun: boolean;
    onOpen: () => void;
}

function RoutineRow({ routine, canRun, onOpen }: RowProps) {
    const { timezone } = usePage<SharedProps>().props;
    const [problem, setProblem] = useState<string>();

    return (
        <li className="py-2">
            <div className="flex items-center gap-1">
                <button
                    type="button"
                    onClick={onOpen}
                    className="-ml-2 grid min-w-0 flex-1 rounded-lg px-2 py-1 text-start text-label text-muted-foreground outline-none hover:bg-accent focus-visible:ring-3 focus-visible:ring-ring/50"
                >
                    <span className="truncate text-body font-medium text-foreground">
                        {reveal(routine.name)}
                    </span>
                    <span>{summarise(routine)}</span>
                    <span>{whatIsNext(routine, timezone)}</span>
                    {routine.owner && <span className="wrap-anywhere">For {routine.owner}</span>}
                    {routine.unchecked && (
                        <span className="text-warning">
                            Not checked.{' '}
                            {routine.by_nano
                                ? 'Written after reading something from outside.'
                                : 'It came with an import or from someone else.'}
                        </span>
                    )}
                </button>
                <RunButton
                    routine={routine}
                    disabled={!canRun || routine.owner !== null}
                    onError={setProblem}
                />
                <ActiveSwitch routine={routine} onError={setProblem} />
            </div>
            <Problem text={problem} className="pt-1" />
        </li>
    );
}
