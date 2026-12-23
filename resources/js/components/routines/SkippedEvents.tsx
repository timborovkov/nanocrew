import { usePage } from '@inertiajs/react';

import { reveal } from '@/lib/reveal';
import { onGithub, SKIPPED } from '@/lib/routines';
import { dateAndTime } from '@/lib/time';
import type { SharedProps, SkippedEvent } from '@/lib/types';

/** The latest events that didn't start a routine, so it's clear why nothing happened. */
export default function SkippedEvents({ events }: { events: SkippedEvent[] }) {
    const { timezone } = usePage<SharedProps>().props;

    if (events.length === 0) {
        return null;
    }

    return (
        <section aria-labelledby="skipped-events" className="space-y-2 text-body-sm">
            <h3 id="skipped-events" className="text-body font-medium">
                Skipped events
            </h3>
            <ol className="divide-y border-y">
                {events.map(({ id, reason, github_event: event, created_at: at }) => (
                    <li key={id} className="flex flex-wrap justify-between gap-x-3 py-2">
                        <time dateTime={at}>{dateAndTime(at, timezone)}</time>
                        <span className="wrap-anywhere text-muted-foreground">
                            {`${event === null ? 'Webhook' : onGithub(reveal(event))} · ${SKIPPED[reason]}`}
                        </span>
                    </li>
                ))}
            </ol>
        </section>
    );
}
