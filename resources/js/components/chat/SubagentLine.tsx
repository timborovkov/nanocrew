import { SplitIcon } from 'lucide-react';

import BesideLine, { Doing } from '@/components/chat/BesideLine';
import StopWork from '@/components/chat/StopWork';
import { useElapsed } from '@/lib/elapsed';
import { useSubagentDraft } from '@/lib/feed';
import { isAtWork, madeFor, stateOf, workedFor } from '@/lib/subagents';
import { describeTool } from '@/lib/tools';
import type { Subagent } from '@/lib/types';

/** One line for a subagent: who it is, what it does now and for how long. It opens beside the chat. */
export default function SubagentLine({ subagent }: { subagent: Subagent }) {
    const { id, name, state } = subagent;
    const isWorking = state === 'working';

    return (
        <BesideLine
            opens={{ subagent: id }}
            icon={SplitIcon}
            name={name}
            working={isWorking}
            kind={madeFor(subagent)}
            detail={subagent.model ?? undefined}
            worked={workedFor(subagent, useElapsed(subagent.worked_ms, isWorking))}
            stop={
                subagent.is_own &&
                isAtWork(subagent) && <StopWork name={name} address={`/subagents/${id}/stop`} />
            }
        >
            <Now subagent={subagent} />
        </BesideLine>
    );
}

function Now({ subagent }: { subagent: Subagent }) {
    const draft = useSubagentDraft(subagent);
    const { state, now } = subagent;
    const use = state === 'working' ? (draft?.tools.at(-1) ?? now) : null;

    if (use) {
        const { title, command } = describeTool(use);

        return <Doing code={command !== undefined}>{title}</Doing>;
    }

    return <Doing bad={state === 'unfinished' || state === 'failed'}>{stateOf(subagent)}</Doing>;
}
