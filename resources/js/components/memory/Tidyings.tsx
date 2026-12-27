import { router, usePage } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { useLiveProp } from '@/lib/feed';
import { whatChanged } from '@/lib/memory';
import { reveal } from '@/lib/reveal';
import { inBackground } from '@/lib/saves';
import { dateAndTime, shortDate } from '@/lib/time';
import { orToast } from '@/lib/toasts';
import type { SharedProps, Tidied, Tidying } from '@/lib/types';

const NO_QUERY = {};

/** What was tidied in a nano's memory lately, and the way back. */
export default function Tidyings() {
    const { props } = usePage<SharedProps & { tidyings?: Tidying[] }>();
    const [tidyings, setTidyings] = useState(props.tidyings);

    useLiveProp('tidyings', NO_QUERY);

    // Other visits don't load this prop, so hold on to the last one...
    if (props.tidyings && props.tidyings !== tidyings) {
        setTidyings(props.tidyings);
    }

    if (!tidyings?.length) {
        return null;
    }

    return (
        <details className="group/tidied">
            <summary className="flex w-fit cursor-pointer list-none items-center gap-1 rounded-md text-body font-medium outline-none focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-10 [&::-webkit-details-marker]:hidden">
                Tidied lately
                <ChevronRightIcon
                    aria-hidden="true"
                    className="size-4 text-muted-foreground group-open/tidied:rotate-90"
                />
            </summary>
            <ol className="mt-2 divide-y border-y">
                {tidyings.map((tidying) => (
                    <Entry key={tidying.id} tidying={tidying} timezone={props.timezone} />
                ))}
            </ol>
        </details>
    );
}

function Entry({ tidying, timezone }: { tidying: Tidying; timezone: string | null }) {
    const { id, at, person, unchecked, changes, until, restored_at: restoredAt, stayed } = tidying;

    function restore() {
        router.post(
            `/tidyings/${id}/restore`,
            {},
            {
                ...inBackground,
                ...orToast,
                optimistic: ({ tidyings }) => ({
                    tidyings: (tidyings as Tidying[] | undefined)?.map((one) =>
                        one.id === id ? { ...one, restored_at: new Date().toISOString() } : one,
                    ),
                }),
            },
        );
    }

    return (
        <li className="space-y-3 py-3 text-body-sm">
            <div className="flex flex-wrap justify-between gap-x-3">
                <time dateTime={at}>{dateAndTime(at, timezone)}</time>
                <span className="text-muted-foreground">
                    {whatChanged(changes)}
                    {person && `, for ${person}`}
                </span>
            </div>
            {unchecked && (
                <p className="text-muted-foreground">These are memories nobody has checked yet.</p>
            )}
            <ul className="space-y-3">
                {changes.map((change) => (
                    <Change key={change.before[0]?.id} change={change} />
                ))}
            </ul>
            {restoredAt ? (
                <p role="status" className="text-muted-foreground">
                    What was there before is back.
                    {stayed > 0 && ' What had changed since then stayed, too.'}
                </p>
            ) : (
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <ConfirmButton
                        label="Undo all of this"
                        title="Bring back what was there before?"
                        action="Bring it back"
                        variant="outline"
                        size="sm"
                        onConfirm={restore}
                    >
                        These memories come back as they were, and aren’t tidied again unless the
                        nano rewrites them. What someone changed since then stays, too.
                    </ConfirmButton>
                    <span className="text-muted-foreground">Until {shortDate(until)}</span>
                </div>
            )}
        </li>
    );
}

function Change({ change: { why, before, after } }: { change: Tidied }) {
    return (
        <li className="space-y-1 wrap-anywhere whitespace-pre-wrap">
            {before.map(({ id, text }) => (
                <p key={id} className="text-muted-foreground">
                    <span className="sr-only">Before: </span>
                    <del>{reveal(text)}</del>
                </p>
            ))}
            {after !== null && (
                <p>
                    <span className="sr-only">Now: </span>
                    {reveal(after)}
                </p>
            )}
            <p className="text-label text-muted-foreground">Why: {reveal(why)}</p>
        </li>
    );
}
