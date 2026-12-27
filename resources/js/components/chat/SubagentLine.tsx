import { Link, usePage } from '@inertiajs/react';
import { ChevronRightIcon, SplitIcon } from 'lucide-react';

import StopSubagent from '@/components/chat/StopSubagent';
import { Spinner } from '@/components/ui/spinner';
import { BESIDE, besideAddress } from '@/lib/beside';
import { useElapsed } from '@/lib/elapsed';
import { useSubagentDraft } from '@/lib/feed';
import { isAtWork, madeFor, stateOf, workedFor } from '@/lib/subagents';
import { describeTool } from '@/lib/tools';
import type { Subagent } from '@/lib/types';
import { cn } from '@/lib/utils';

/** One line for a subagent: who it is, what it does now and for how long. It opens beside the chat. */
export default function SubagentLine({ subagent }: { subagent: Subagent }) {
    const { url } = usePage();
    const isWorking = subagent.state === 'working';
    const worked = workedFor(subagent, useElapsed(subagent.worked_ms, isWorking));
    const made = madeFor(subagent);

    return (
        <div
            data-from="tool"
            className="chat-tool @container/subagent flex min-h-6 items-center gap-1"
        >
            <Link
                href={besideAddress(url, { subagent: subagent.id })}
                {...BESIDE}
                className="-ml-1.5 flex min-w-0 flex-1 items-center gap-2 rounded-md px-1.5 outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75"
            >
                {isWorking ? (
                    <Spinner aria-hidden="true" className="size-3.5 shrink-0" />
                ) : (
                    <SplitIcon aria-hidden="true" className="size-3.5 shrink-0" />
                )}
                <span
                    className={cn(
                        'shrink-0 truncate text-foreground',
                        made ? 'max-w-2/5 @lg/subagent:max-w-1/2' : 'max-w-1/2',
                    )}
                >
                    {subagent.name}
                </span>
                {made && <span className="shrink-0">{made}</span>}
                {/* On a phone there's no room for it, and the panel says it too. */}
                {subagent.model && (
                    <span className="-ml-1 hidden max-w-1/3 shrink-0 truncate @lg/subagent:inline">
                        · {subagent.model}
                    </span>
                )}
                <Doing subagent={subagent} />
                <ChevronRightIcon aria-hidden="true" className="-ml-1 size-3.5 shrink-0" />
                {worked && <span className="ml-auto shrink-0 tabular-nums">{worked}</span>}
            </Link>
            {/* The times stay in line, whether there's something to stop or not. */}
            <span className="flex w-6 shrink-0 justify-center pointer-coarse:w-10">
                {subagent.is_own && isAtWork(subagent) && <StopSubagent subagent={subagent} />}
            </span>
        </div>
    );
}

function Doing({ subagent }: { subagent: Subagent }) {
    const draft = useSubagentDraft(subagent);
    const { state, now } = subagent;

    if (state === 'working') {
        const use = draft?.tools.at(-1) ?? now;
        const { title, command } = use ? describeTool(use) : { title: stateOf(subagent) };

        return (
            <span className={cn('min-w-0 truncate', command && 'font-mono text-label leading-4.5')}>
                {title}
            </span>
        );
    }

    const isBad = state === 'unfinished' || state === 'failed';

    return (
        <span className={cn('min-w-0 truncate', isBad && 'text-warning')}>{stateOf(subagent)}</span>
    );
}
