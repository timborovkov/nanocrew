import { useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';

import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import type { UsageReport } from '@/lib/types';
import { barAfter, bars, overTime } from '@/lib/usage';
import type { Bar, Measure } from '@/lib/usage';

interface Props {
    usage: UsageReport;
    measure: Measure;
}

/** What was used, by day or, for a long history, by month. */
export default function UsageBars({ usage, measure }: Props) {
    const all = bars(usage, measure);
    const row = useRef<HTMLDivElement>(null);
    const [visited, setVisited] = useState('');
    const newest = all.length - 1;
    const last = all.findIndex(({ key }) => key === visited);
    // The tab key stops once, at the bar they were on. The arrow keys do the rest...
    const stop = last < 0 ? newest : last;

    if (newest < 1) {
        return null;
    }

    function move(event: KeyboardEvent) {
        const next = barAfter(event.key, stop, all.length);

        if (next !== stop) {
            event.preventDefault();
            row.current?.querySelectorAll('button')[next]?.focus();
        }
    }

    return (
        <section aria-labelledby="over-time">
            <h2 id="over-time" className="mb-4 text-heading3 font-medium">
                {overTime(measure, all)}
            </h2>
            <div ref={row} className="flex h-32 gap-px border-b sm:gap-0.5">
                {all.map((bar, index) => (
                    <Column
                        key={bar.key}
                        bar={bar}
                        tabIndex={index === stop ? 0 : -1}
                        onFocus={() => setVisited(bar.key)}
                        onKeyDown={move}
                    />
                ))}
            </div>
            <p
                aria-hidden="true"
                className="mt-1.5 flex justify-between text-label text-muted-foreground"
            >
                <span>{all[0]?.label}</span>
                <span>{all[newest]?.label}</span>
            </p>
        </section>
    );
}

interface ColumnProps {
    bar: Bar;
    tabIndex: number;
    onFocus: () => void;
    onKeyDown: (event: KeyboardEvent) => void;
}

function Column({ bar, ...props }: ColumnProps) {
    const text = `${bar.label}: ${bar.text}`;

    return (
        <Tooltip>
            <TooltipTrigger
                {...props}
                aria-label={text}
                className="flex min-w-0 flex-1 items-end justify-center rounded-t-sm outline-none hover:bg-accent focus-visible:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
            >
                <span
                    style={{ height: `${bar.height}%` }}
                    className="w-full max-w-8 rounded-t-sm bg-(--series-1)"
                />
            </TooltipTrigger>
            <TooltipContent>{text}</TooltipContent>
        </Tooltip>
    );
}
