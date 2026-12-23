import { usePage } from '@inertiajs/react';
import { useState } from 'react';

import OthersRoutine from '@/components/routines/OthersRoutine';
import RoutineEditor from '@/components/routines/RoutineEditor';
import RoutineList from '@/components/routines/RoutineList';
import { Spinner } from '@/components/ui/spinner';
import { useLiveProp } from '@/lib/feed';
import { readRoutineDraft } from '@/lib/routine-drafts';
import type { Nano, Routine } from '@/lib/types';

const NO_QUERY = {};

export default function RoutinesPanel({ nano }: { nano: Nano }) {
    const { props } = usePage<{ routines?: Routine[] }>();
    const [routines, setRoutines] = useState(props.routines);
    const [open, setOpen] = useState<number | 'new' | null>(
        () => readRoutineDraft(nano.id)?.open ?? null,
    );

    useLiveProp('routines', NO_QUERY);

    // Other visits don't load this prop, so hold on to the last one...
    if (props.routines && props.routines !== routines) {
        setRoutines(props.routines);
    }

    if (!routines) {
        return (
            <div className="flex justify-center p-8">
                <Spinner aria-label="Loading" />
            </div>
        );
    }

    const routine = routines.find(({ id }) => id === open);

    if (routine?.owner) {
        return (
            <OthersRoutine
                nano={nano}
                routine={routine}
                owner={routine.owner}
                onClose={() => setOpen(null)}
            />
        );
    }

    if (open === 'new' || routine) {
        return (
            <RoutineEditor key={open} nano={nano} routine={routine} onClose={() => setOpen(null)} />
        );
    }

    return (
        <RoutineList
            nano={nano}
            routines={routines}
            onOpen={(id) => setOpen(id)}
            onCreate={() => setOpen('new')}
        />
    );
}
