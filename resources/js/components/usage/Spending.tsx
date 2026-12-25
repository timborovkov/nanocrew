import { router } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import LimitField from '@/components/usage/LimitField';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import type { Spending as SpendingCard } from '@/lib/types';

const stay = { preserveScroll: true, preserveState: true };

/** What someone's nanos may spend, and the switch that stops all of them. */
export default function Spending({ spending }: { spending: SpendingCard }) {
    const [problem, setProblem] = useState<string>();

    function save(limit: number | null) {
        setProblem(undefined);
        inTurn((done) =>
            router.put(
                '/settings/spending-limit',
                { limit },
                {
                    ...inBackground,
                    ...orSay(setProblem),
                    onError: (errors) => setProblem(errors.limit),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <>
            <section aria-labelledby="spending" className="space-y-4">
                <div>
                    <h2 id="spending" className="mb-1 text-heading3 font-medium">
                        Spending limit
                    </h2>
                    <p className="text-body text-muted-foreground">
                        When your nanos reach it, they stop until the next month or until you raise
                        it. An answer that’s under way still counts, so it can end up a little over.
                        A ChatGPT plan and models without a known price don’t count.
                    </p>
                </div>
                <LimitField
                    label="Most to spend in a month, in dollars"
                    hint="For all your nanos together. Leave it empty for no limit. Months are in UTC."
                    limit={spending.limit}
                    spent={spending.spent}
                    problem={problem}
                    onSave={save}
                />
            </section>
            <Pause isPaused={spending.paused} />
        </>
    );
}

function Pause({ isPaused }: { isPaused: boolean }) {
    const [problem, setProblem] = useState<string>();
    const options = { ...stay, ...orSay(setProblem), onStart: () => setProblem(undefined) };

    return (
        <section aria-labelledby="pause" className="space-y-4">
            <div>
                <h2 id="pause" className="mb-1 text-heading3 font-medium">
                    Pause everything
                </h2>
                <p className="text-body text-muted-foreground">
                    {isPaused
                        ? 'All your nanos are paused. They don’t answer, and your routines don’t run.'
                        : 'Stop all your nanos at once, whatever they’re doing for you.'}
                </p>
            </div>
            {isPaused ? (
                <Button onClick={() => router.delete('/settings/pause', options)}>
                    Resume all nanos
                </Button>
            ) : (
                <ConfirmButton
                    label="Pause all nanos"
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
        </section>
    );
}
