import { router } from '@inertiajs/react';
import { useState } from 'react';

import Setting from '@/components/settings/Setting';
import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { orSay } from '@/lib/saves';

/** The switch that stops all of someone's nanos. */
export default function Pause({ isPaused }: { isPaused: boolean }) {
    const [problem, setProblem] = useState<string>();
    const options = {
        preserveScroll: true,
        preserveState: true,
        ...orSay(setProblem),
        onStart: () => setProblem(undefined),
    };

    return (
        <Setting
            id="pause"
            title={isPaused ? 'All your nanos are paused' : 'Pause all nanos'}
            about={
                isPaused
                    ? 'They don’t answer, and your routines don’t run.'
                    : 'Stops whatever they’re doing for you.'
            }
            className="space-y-2"
        >
            {isPaused ? (
                <Button size="sm" onClick={() => router.delete('/settings/pause', options)}>
                    Resume all nanos
                </Button>
            ) : (
                <ConfirmButton
                    label="Pause"
                    title="Pause all your nanos?"
                    action="Pause all nanos"
                    variant="outline"
                    onConfirm={() => router.post('/settings/pause', {}, options)}
                >
                    What they’re doing for you now ends, and so do questions that wait for your
                    answer. They leave meetings they’re in. Until you resume them, they don’t answer
                    you and your routines don’t run. Work they do for other people goes on.
                </ConfirmButton>
            )}
            <Problem text={problem} />
        </Setting>
    );
}
