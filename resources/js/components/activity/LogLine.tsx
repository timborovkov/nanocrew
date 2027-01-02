import { Link } from '@inertiajs/react';
import { ChevronDownIcon } from 'lucide-react';
import { useId, useState } from 'react';

import { detailsOf } from '@/lib/activity-log';
import type { LogEntry } from '@/lib/activity-log';
import { cn } from '@/lib/utils';

/** One thing that was done, or the same several times, which opens. */
export default function LogLine({ fold }: { fold: LogEntry[] }) {
    const [isOpen, setIsOpen] = useState(false);
    const id = useId();
    const [first] = fold;

    if (!first) {
        return null;
    }

    return (
        <li className="grid grid-cols-[4.5rem_minmax(0,1fr)] gap-x-3 px-4 py-3 @xl/settings:grid-cols-[4.5rem_minmax(0,1fr)_11rem]">
            <Time at={first.at} />
            <div className="min-w-0 space-y-0.5">
                <p className="text-body wrap-anywhere">
                    {first.text}
                    {fold.length > 1 && (
                        <span className="text-muted-foreground tabular-nums">
                            , {fold.length} times
                        </span>
                    )}
                </p>
                {fold.length === 1 && <Details entry={first} />}
                <div className="flex flex-wrap gap-x-4">
                    {fold.length > 1 && (
                        <button
                            type="button"
                            aria-expanded={isOpen}
                            aria-controls={id}
                            className="inline-flex items-center gap-1 rounded-sm text-body-sm text-link outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-10"
                            onClick={() => setIsOpen(!isOpen)}
                        >
                            {isOpen ? 'Hide each' : 'Show each'}
                            <ChevronDownIcon
                                aria-hidden
                                className={cn('size-3.5', isOpen && 'rotate-180')}
                            />
                        </button>
                    )}
                    {first.chat && (
                        <Link
                            href={first.chat}
                            className="inline-flex items-center rounded-sm text-body-sm text-link outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:min-h-10"
                        >
                            {first.chat.startsWith('/pages/')
                                ? 'Open the artifact'
                                : 'Open the chat'}
                        </Link>
                    )}
                </div>
                {isOpen && (
                    <ul id={id} className="space-y-1 pt-1">
                        {fold.map((entry) => (
                            <li key={entry.id} className="flex gap-3">
                                <Time at={entry.at} hasSeconds />
                                <Details entry={entry} />
                            </li>
                        ))}
                    </ul>
                )}
            </div>
            {first.decision && (
                <p
                    className={cn(
                        'col-start-2 text-body-sm text-muted-foreground @xl/settings:col-start-3',
                        first.refused && 'text-destructive',
                    )}
                >
                    {first.decision}
                </p>
            )}
        </li>
    );
}

function Details({ entry }: { entry: LogEntry }) {
    const text = detailsOf(entry).join(' · ');

    return text && <p className="text-body-sm wrap-anywhere text-muted-foreground">{text}</p>;
}

function Time({ at, hasSeconds = false }: { at: string; hasSeconds?: boolean }) {
    const time = new Date(at).toLocaleTimeString([], {
        hour: 'numeric',
        minute: '2-digit',
        second: hasSeconds ? '2-digit' : undefined,
    });

    return (
        <time
            dateTime={at}
            className="shrink-0 pt-0.5 text-label text-muted-foreground tabular-nums"
        >
            {time}
        </time>
    );
}
