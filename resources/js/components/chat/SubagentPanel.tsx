import { useRef } from 'react';

import { Progress, Task } from '@/components/chat/BesideHead';
import { Bubble } from '@/components/chat/Bubble';
import ChatError from '@/components/chat/ChatError';
import ChatLine from '@/components/chat/ChatLine';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import Speaker from '@/components/chat/Speaker';
import StopWork from '@/components/chat/StopWork';
import Timeline from '@/components/chat/Timeline';
import WatchedScreen from '@/components/computer/WatchedScreen';
import SidePanel from '@/components/SidePanel';
import { linesOf } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import { currentEntries } from '@/lib/chat';
import { useElapsed } from '@/lib/elapsed';
import { useSubagentDraft } from '@/lib/feed';
import { useEnding, usePageVisible } from '@/lib/screen';
import { isAtWork, madeFor, stateOf, stepsOf, whyWithoutSteps, workedFor } from '@/lib/subagents';
import type { Face, Nano, OpenedSubagent, Service } from '@/lib/types';

interface Props {
    subagent: OpenedSubagent;
    /** The nano it works for. */
    nano: Pick<Nano, 'id' | 'name'> & Face;
    services: Service[];
    onClose: () => void;
}

const NOTHING: ReadonlySet<never> = new Set();

/** What a subagent was asked, what it did, and what came of it. */
export default function SubagentPanel({ subagent, nano, services, onClose }: Props) {
    const scroller = useRef<HTMLDivElement>(null);
    const { id, name, runs, task, state, error } = subagent;
    const isWorking = state === 'working';
    const entries = stepsOf(currentEntries(subagent, useSubagentDraft(subagent)), task);
    const lines = linesOf(entries, {
        cards: [],
        runs,
        folds: false,
        opened: NOTHING,
        kept: NOTHING,
    });

    return (
        <SidePanel label={name} onClose={onClose}>
            <div className="flex h-full flex-col">
                <div className="shrink-0 space-y-2 px-4 pt-3">
                    <Progress
                        working={isWorking}
                        about={[madeFor(subagent), subagent.model, stateOf(subagent)]}
                        worked={workedFor(subagent, useElapsed(subagent.worked_ms, isWorking))}
                        stop={
                            subagent.is_own &&
                            isAtWork(subagent) && (
                                <StopWork name={name} address={`/subagents/${id}/stop`} />
                            )
                        }
                    />
                    <Task text={task} />
                    {subagent.on_desktop && <OwnDesktop subagent={subagent} />}
                </div>
                <Timeline scroller={scroller}>
                    {lines.map((line) => (
                        <Step key={line.key} line={line} nano={nano} services={services} />
                    ))}
                    {subagent.entries.length === 0 && <Result subagent={subagent} />}
                    {error && <ChatError>{error}</ChatError>}
                </Timeline>
            </div>
        </SidePanel>
    );
}

/** The desktop it uses, which closes once it's done. To step in, its owner stops it. */
function OwnDesktop({ subagent }: { subagent: OpenedSubagent }) {
    const visible = usePageVisible();
    const connection = useEnding(visible);

    return (
        <figure className="overflow-hidden rounded-xl border bg-muted">
            <WatchedScreen
                label={`The desktop of ${subagent.name}`}
                nanoId={subagent.nano_id}
                screen="desktop"
                subagentId={subagent.id}
                connection={connection}
                ending={connection.ending}
                wanted={visible}
            />
        </figure>
    );
}

interface StepProps extends Pick<Props, 'nano' | 'services'> {
    line: Line;
}

function Step({ line, nano, services }: StepProps) {
    // Only its nano writes to it...
    if (line.kind === 'said' && line.entry.by === 'user' && line.entry.trigger === 'subagent') {
        return (
            <Message
                name={line.key}
                from="peer"
                label={`Message from ${nano.name}`}
                text={line.entry.text}
                heading={<Speaker face={nano} name={nano.name} />}
            >
                <Markdown inPassages text={line.entry.text} />
            </Message>
        );
    }

    if (line.kind === 'said') {
        return <Bubble nano={nano} entry={line.entry} />;
    }

    return (
        <ChatLine
            line={line}
            nano={nano}
            exchanges={[]}
            services={services}
            startingComputer={false}
            onOpen={ignore}
            onToggle={ignore}
        />
    );
}

function ignore() {}

/** What's left of it for others, and once its steps are gone. */
function Result({ subagent }: { subagent: OpenedSubagent }) {
    const { id, result } = subagent;
    const why = whyWithoutSteps(subagent);

    return (
        <>
            {result && (
                <Message name={`subagent-${id}`} from="nano" label="What it said" text={result}>
                    <Markdown inPassages text={result} />
                </Message>
            )}
            {why && <p className="chat-note">{why}</p>}
        </>
    );
}
