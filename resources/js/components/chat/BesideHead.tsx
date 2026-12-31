import { useState } from 'react';
import type { ReactNode } from 'react';

import { Spinner } from '@/components/ui/spinner';
import { cn } from '@/lib/utils';

interface ProgressProps {
    working: boolean;
    /** What it is and how it stands. Anything missing is left out. */
    about: (string | null | undefined)[];
    worked?: string;
    /** Left out if there's nothing to stop. */
    stop?: ReactNode;
}

/** How work stands, at the top of its panel. */
export function Progress({ working, about, worked, stop }: ProgressProps) {
    return (
        <div className="flex min-h-6 items-center gap-2 text-body-sm text-muted-foreground">
            {working && <Spinner aria-hidden="true" className="size-3.5" />}
            <p className="min-w-0 flex-1 wrap-anywhere">
                {about.filter(Boolean).join(' · ')}
                {worked && <span className="tabular-nums"> · {worked}</span>}
            </p>
            {stop}
        </div>
    );
}

/** More of a task than this may not fit on a few lines. */
const LONG = 220;

/** What it was given to do. */
export function Task({ text }: { text: string }) {
    const [isWhole, setIsWhole] = useState(false);
    const isLong = text.length > LONG || text.split('\n').length > 4;

    return (
        <div>
            <p
                dir="auto"
                className={cn(
                    'text-body wrap-anywhere whitespace-pre-wrap',
                    isLong && (isWhole ? 'max-h-[40vh] overflow-y-auto' : 'line-clamp-4'),
                )}
            >
                {text}
            </p>
            {isLong && (
                <button
                    type="button"
                    aria-expanded={isWhole}
                    onClick={() => setIsWhole(!isWhole)}
                    className="mt-1 rounded-sm text-body-sm text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75"
                >
                    {isWhole ? 'Show less' : 'Show all'}
                </button>
            )}
        </div>
    );
}
