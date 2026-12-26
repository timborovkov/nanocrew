import { router } from '@inertiajs/react';

import { Switch } from '@/components/ui/switch';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    onError: (reason: string | undefined) => void;
}

/** Pauses a routine or turns it back on, right away. */
export default function ActiveSwitch({ routine, onError }: Props) {
    function setActive(active: boolean) {
        onError(undefined);
        inTurn((done) =>
            router.patch(
                `/routines/${routine.id}`,
                { active },
                {
                    ...inBackground,
                    ...orSay(onError),
                    optimistic: ({ routines }) =>
                        routines
                            ? {
                                  routines: (routines as Routine[]).map((one) =>
                                      one.id === routine.id ? { ...one, active } : one,
                                  ),
                              }
                            : undefined,
                    onError: (errors) => onError(Object.values(errors)[0]),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <Switch
            aria-label={`${routine.name} is active`}
            checked={routine.active}
            // Someone else can only pause it. Turning it on again takes their accounts...
            disabled={routine.over || (routine.owner !== null && !routine.active)}
            onCheckedChange={setActive}
        />
    );
}
