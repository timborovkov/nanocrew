// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { usePage } from '@inertiajs/react';

import { asksMore, RUN_STATES } from '@/lib/routines';
import { dateAndTime } from '@/lib/time';
import type { ApprovalMode, Routine, SharedProps } from '@/lib/types';

interface Props {
    routine: Routine;
    mode: ApprovalMode;
}

/** A routine's latest runs, and what came of them. */
export default function RunHistory({ routine, mode }: Props) {
    const { runs } = routine;
    const { timezone } = usePage<SharedProps>().props;

    return (
        <section aria-labelledby="run-history" className="space-y-2">
            <h3 id="run-history" className="text-body font-medium">
                Run history
            </h3>
            {runs.length === 0 && (
                <p className="text-body-sm text-muted-foreground">It hasn’t run yet.</p>
            )}
            {!routine.owner && asksMore(routine, mode) && (
                <p className="text-body-sm text-muted-foreground">
                    Nobody checked this routine, so it asks you for what Auto would normally allow.
                </p>
            )}
            <ul className="divide-y">
                {runs.map((run) => (
                    <li key={run.id} className="space-y-1 py-2 text-body-sm">
                        <p className="flex justify-between gap-3">
                            <time dateTime={run.started_at}>
                                {dateAndTime(run.started_at, timezone)}
                            </time>
                            <span
                                className={
                                    run.status === 'failed'
                                        ? 'text-destructive'
                                        : 'text-muted-foreground'
                                }
                            >
                                {run.webhook && 'Webhook · '}
                                {RUN_STATES[run.status]}
                            </span>
                        </p>
                        {run.expired && (
                            <p className="text-warning">
                                It asked for {routine.owner ? 'an' : 'your'} OK, and stopped waiting
                                after 30 minutes.
                            </p>
                        )}
                        {run.result && (
                            <p className="line-clamp-4 wrap-anywhere text-muted-foreground">
                                {run.result}
                            </p>
                        )}
                    </li>
                ))}
            </ul>
        </section>
    );
}
