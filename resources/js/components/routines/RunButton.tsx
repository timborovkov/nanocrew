import { router } from '@inertiajs/react';
import { PlayIcon, SquareIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { currentRun } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    disabled?: boolean;
    /** Says what it does in words, where there's room. */
    labelled?: boolean;
    onError: (reason: string | undefined) => void;
}

/** Starts a routine now, or stops the run it's on. */
export default function RunButton({ routine, disabled, labelled, onError }: Props) {
    const url = `/routines/${routine.id}/run`;
    const visit = {
        ...inBackground,
        ...ifOffline(onError),
        onStart: () => onError(undefined),
        onError: (errors: Record<string, string>) => onError(Object.values(errors)[0]),
    };

    const going = currentRun(routine) !== undefined;
    const label = going ? 'Stop' : 'Run now';

    return (
        <Button
            variant={labelled ? 'secondary' : 'ghost'}
            size={labelled ? 'sm' : 'icon'}
            aria-label={labelled ? undefined : `${label}: ${routine.name}`}
            title={labelled ? undefined : label}
            disabled={!going && disabled}
            onClick={() => (going ? router.delete(url, visit) : router.post(url, {}, visit))}
        >
            {going ? <SquareIcon /> : <PlayIcon />}
            {labelled && label}
        </Button>
    );
}
