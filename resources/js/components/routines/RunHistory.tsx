import { usePage } from '@inertiajs/react';

import { reveal } from '@/lib/reveal';
import { asksMore, howItWent, onGithub } from '@/lib/routines';
import { dateAndTime } from '@/lib/time';
import type { ApprovalMode, Routine, RoutineRun, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    routine: Routine;
    mode: ApprovalMode;
}

/** What came of a routine's latest runs. */
export default function RunHistory({ routine, mode }: Props) {
    const { timezone } = usePage<SharedProps>().props;

    return (
        <section aria-labelledby="run-history" className="space-y-2 text-body-sm">
            <h3 id="run-history" className="text-body font-medium">
                Run history
            </h3>
            {!routine.owner && asksMore(routine, mode) && (
                <p className="text-muted-foreground">
                    Nobody checked this routine, so it asks you for what Auto would normally allow.
                </p>
            )}
            {routine.runs.length > 0 ? (
                <ol className="divide-y border-y">
                    {routine.runs.map((run) => (
                        <Run key={run.id} run={run} owner={routine.owner} timezone={timezone} />
                    ))}
                </ol>
            ) : (
                <p className="text-muted-foreground">It hasn’t run yet.</p>
            )}
        </section>
    );
}

interface RunProps {
    run: RoutineRun;
    /** Whose routine it is, if that's someone else. */
    owner: string | null;
    timezone: string | null;
}

function startedBy({ webhook, github_event: event }: RoutineRun): string | undefined {
    if (event !== null) {
        return onGithub(event);
    }

    return webhook ? 'Webhook' : undefined;
}

function Run({ run, owner, timezone }: RunProps) {
    const { started_at: start, status, expired, result, check_said: said } = run;

    return (
        <li className="space-y-0.5 py-2">
            <div className="flex flex-wrap justify-between gap-x-3">
                <time dateTime={start}>{dateAndTime(start, timezone)}</time>
                <span
                    className={cn(
                        'text-muted-foreground',
                        status === 'failed' && 'text-destructive',
                    )}
                >
                    {[startedBy(run), howItWent(run)].filter(Boolean).join(' · ')}
                </span>
            </div>
            {expired && (
                <p className="text-warning">
                    It asked for {owner ? 'an' : 'your'} OK, and stopped waiting after 30 minutes.
                </p>
            )}
            {result && <p className="line-clamp-4 wrap-anywhere text-muted-foreground">{result}</p>}
            {said && (
                <p className="line-clamp-4 font-mono text-label wrap-anywhere whitespace-pre-wrap text-muted-foreground">
                    {reveal(said)}
                </p>
            )}
        </li>
    );
}
