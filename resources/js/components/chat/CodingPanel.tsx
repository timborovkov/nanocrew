import {
    FilePenLineIcon,
    FileTextIcon,
    GlobeIcon,
    SearchIcon,
    SquareTerminalIcon,
    WrenchIcon,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { useRef } from 'react';

import { Task } from '@/components/chat/BesideHead';
import ChatError from '@/components/chat/ChatError';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import PullCard from '@/components/chat/PullCard';
import Speaker from '@/components/chat/Speaker';
import StopWork from '@/components/chat/StopWork';
import Timeline from '@/components/chat/Timeline';
import ToolLine from '@/components/chat/ToolLine';
import AgentLogo from '@/components/coding/AgentLogo';
import WorkplaceLink from '@/components/coding/WorkplaceLink';
import SidePanel from '@/components/SidePanel';
import { AGENTS } from '@/lib/coding';
import {
    codedFor,
    codingState,
    describeStep,
    isCoding,
    isCodingOrWaits,
    whyWithoutCodingSteps,
} from '@/lib/coding-sessions';
import { useElapsed } from '@/lib/elapsed';
import { reveal } from '@/lib/reveal';
import type { CodingStep, Face, Nano, OpenedCoding } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    session: OpenedCoding;
    /** The nano it works for. */
    nano: Pick<Nano, 'id' | 'name'> & Face;
    onClose: () => void;
}

/** What a coding agent was asked, what it did, and what came of it. */
export default function CodingPanel({ session, nano, onClose }: Props) {
    const scroller = useRef<HTMLDivElement>(null);
    const {
        id,
        agent,
        workplace,
        repository,
        task,
        steps,
        state,
        error,
        can,
        pull_request: pull,
    } = session;
    const isWorking = isCoding(session);
    const name = reveal(session.name);
    const worked = codedFor(session, useElapsed(session.worked_ms, isWorking));
    const why = whyWithoutCodingSteps(session);

    return (
        <SidePanel label={name} onClose={onClose}>
            <div className="flex h-full flex-col">
                <div className="shrink-0 space-y-3 border-b px-4 py-3">
                    <div className="flex items-center gap-3">
                        <AgentLogo agent={agent} />
                        <div className="min-w-0 flex-1">
                            <p className="font-medium">{AGENTS[agent].name}</p>
                            <p className="text-body-sm text-muted-foreground tabular-nums">
                                <span
                                    className={cn(
                                        isWorking && 'shimmer',
                                        (state === 'unfinished' || state === 'failed') &&
                                            'text-warning',
                                    )}
                                >
                                    {codingState(session)}
                                </span>
                                {worked && ` · ${worked}`}
                            </p>
                        </div>
                        {isCodingOrWaits(session) && can.stop && (
                            <StopWork name={name} address={`/coding-sessions/${id}/stop`} framed />
                        )}
                    </div>
                    <WorkplaceLink workplace={workplace} repository={repository} />
                    {task && <Task text={reveal(task)} />}
                </div>
                <Timeline scroller={scroller}>
                    {steps.map((step) => (
                        <Step
                            key={step.id}
                            step={step}
                            name={`coding-${step.id}`}
                            agent={AGENTS[agent].name}
                            nano={nano}
                        />
                    ))}
                    {why && <p className="chat-note">{why}</p>}
                    {error && <ChatError>{error}</ChatError>}
                    {pull && <PullCard pull={pull} />}
                    {!isCodingOrWaits(session) && !error && can.follow_up && (
                        <p className="chat-note">
                            To have it do more, ask {nano.name} in the chat. It still knows what it
                            did here.
                        </p>
                    )}
                </Timeline>
            </div>
        </SidePanel>
    );
}

const ICONS: Record<Exclude<CodingStep['kind'], 'told' | 'said'>, LucideIcon> = {
    ran: SquareTerminalIcon,
    changed: FilePenLineIcon,
    read: FileTextIcon,
    searched: SearchIcon,
    looked_up: GlobeIcon,
    used: WrenchIcon,
};

interface StepProps extends Pick<Props, 'nano'> {
    step: CodingStep;
    name: string;
    agent: string;
}

function Step({ step, name, agent, nano }: StepProps) {
    const { kind } = step;

    if (kind !== 'said' && kind !== 'told') {
        return <ToolLine icon={ICONS[kind]} title={describeStep(step)} code={kind === 'ran'} />;
    }

    const isTold = kind === 'told';
    const text = reveal(step.text);

    return (
        <Message
            name={name}
            from={isTold ? 'peer' : 'nano'}
            label={`Message from ${isTold ? nano.name : agent}`}
            text={text}
            heading={isTold && <Speaker face={nano} name={nano.name} />}
        >
            <Markdown inPassages text={text} />
        </Message>
    );
}
