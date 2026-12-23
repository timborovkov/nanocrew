// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { useState } from 'react';

import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import type { UsageReport } from '@/lib/types';
import { barAfter, bars } from '@/lib/usage';

/** Tokens for each day, or each month of a long history. */
export default function UsageBars({ usage }: { usage: UsageReport }) {
    const shown = bars(usage);
    // Tab stops at one bar, the newest at first, and the arrow keys go to the others...
    const [chosen, setChosen] = useState<string>();
    const stop = shown.find(({ key }) => key === chosen) ?? shown.at(-1);

    if (shown.length < 2) {
        return null;
    }

    return (
        <section aria-label="Tokens over time" className="rounded-xl border p-4">
            <h3 className="mb-3 text-body font-medium">Tokens over time</h3>
            <div className="flex h-24 items-end gap-0.5">
                {shown.map((bar, index) => {
                    const label = `${bar.label}: ${bar.tokens.toLocaleString('en-US')} tokens, ${bar.spend}`;

                    return (
                        <Tooltip key={bar.key}>
                            <TooltipTrigger
                                aria-label={label}
                                tabIndex={bar === stop ? 0 : -1}
                                onFocus={() => setChosen(bar.key)}
                                onKeyDown={(event) => {
                                    const next = barAfter(event.key, index, shown.length);
                                    const other = event.currentTarget.parentElement?.children[next];

                                    if (next !== index && other instanceof HTMLElement) {
                                        event.preventDefault();
                                        other.focus();
                                    }
                                }}
                                className="flex h-full min-w-0 flex-1 items-end rounded-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
                            >
                                <span
                                    className="mx-auto w-full max-w-8 rounded-t-sm bg-primary"
                                    style={{ height: `${bar.height}%` }}
                                />
                            </TooltipTrigger>
                            <TooltipContent>{label}</TooltipContent>
                        </Tooltip>
                    );
                })}
            </div>
            <div
                aria-hidden="true"
                className="flex justify-between border-t pt-1 text-caption text-muted-foreground"
            >
                <span>{shown.at(0)?.label}</span>
                <span>{shown.at(-1)?.label}</span>
            </div>
        </section>
    );
}
