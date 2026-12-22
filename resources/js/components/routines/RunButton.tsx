import { router } from '@inertiajs/react';
import { PlayIcon, SquareIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { currentRun } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    disabled?: boolean;
    onError: (reason: string | undefined) => void;
}

/** Starts a routine now, or stops the run it's on. */
export default function RunButton({ routine, disabled, onError }: Props) {
    const url = `/routines/${routine.id}/run`;
    const visit = {
        ...inBackground,
        ...ifOffline(onError),
        onStart: () => onError(undefined),
        onError: (errors: Record<string, string>) => onError(Object.values(errors)[0]),
    };

    if (currentRun(routine)) {
        return (
            <Button
                variant="ghost"
                size="icon"
                aria-label={`Stop ${routine.name}`}
                title="Stop"
                onClick={() => router.delete(url, visit)}
            >
                <SquareIcon />
            </Button>
        );
    }

    return (
        <Button
            variant="ghost"
            size="icon"
            aria-label={`Run ${routine.name} now`}
            title="Run now"
            disabled={disabled}
            onClick={() => router.post(url, {}, visit)}
        >
            <PlayIcon />
        </Button>
    );
}
