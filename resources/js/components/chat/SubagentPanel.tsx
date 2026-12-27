import { useRef, useState } from 'react';

import { Bubble } from '@/components/chat/Bubble';
import ChatError from '@/components/chat/ChatError';
import ChatLine from '@/components/chat/ChatLine';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import Speaker from '@/components/chat/Speaker';
import StopSubagent from '@/components/chat/StopSubagent';
import Timeline from '@/components/chat/Timeline';
import WatchedScreen from '@/components/computer/WatchedScreen';
import SidePanel from '@/components/SidePanel';
import { Spinner } from '@/components/ui/spinner';
import { linesOf } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import { currentEntries } from '@/lib/chat';
import { useElapsed } from '@/lib/elapsed';
import { useSubagentDraft } from '@/lib/feed';
import { useEnding, usePageVisible } from '@/lib/screen';
import { isAtWork, madeFor, stateOf, stepsOf, whyWithoutSteps, workedFor } from '@/lib/subagents';
import type { Face, Nano, OpenedSubagent, Service } from '@/lib/types';
import { cn } from '@/lib/utils';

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
    const { runs, task, error } = subagent;
    const entries = stepsOf(currentEntries(subagent, useSubagentDraft(subagent)), task);
    const lines = linesOf(entries, {
        cards: [],
        runs,
        folds: false,
        opened: NOTHING,
        kept: NOTHING,
    });

    return (
        <SidePanel label={subagent.name} onClose={onClose}>
            <div className="flex h-full flex-col">
                <div className="shrink-0 space-y-2 px-4 pt-3">
                    <Progress subagent={subagent} />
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

function Progress({ subagent }: { subagent: OpenedSubagent }) {
    const isWorking = subagent.state === 'working';
    const worked = workedFor(subagent, useElapsed(subagent.worked_ms, isWorking));

    return (
        <div className="flex min-h-6 items-center gap-2 text-body-sm text-muted-foreground">
            {isWorking && <Spinner aria-hidden="true" className="size-3.5" />}
            <p className="min-w-0 flex-1 wrap-anywhere">
                {[madeFor(subagent), subagent.model, stateOf(subagent)].filter(Boolean).join(' · ')}
                {worked && <span className="tabular-nums"> · {worked}</span>}
            </p>
            {subagent.is_own && isAtWork(subagent) && <StopSubagent subagent={subagent} />}
        </div>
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

/** More of a task than this may not fit on a few lines. */
const LONG = 220;

function Task({ text }: { text: string }) {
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
