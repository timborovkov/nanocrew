import { memo } from 'react';

import AnswerCard from '@/components/chat/AnswerCard';
import { Bubble, HiddenRuns } from '@/components/chat/Bubble';
import type { Actions } from '@/components/chat/Bubble';
import CodingLine from '@/components/chat/CodingLine';
import ExchangeEntry from '@/components/chat/ExchangeEntry';
import FoldLine from '@/components/chat/FoldLine';
import PullCard from '@/components/chat/PullCard';
import SubagentLine from '@/components/chat/SubagentLine';
import ToolBlock from '@/components/chat/ToolBlock';
import WaitingCard from '@/components/chat/WaitingCard';
import type { Line } from '@/lib/activity';
import { isAlike } from '@/lib/same';
import { approvalNote, exchangeIn } from '@/lib/teamwork';
import type { CodingSession, Exchange, Service, Subagent } from '@/lib/types';

interface Props extends Actions {
    line: Line;
    /** The group it's in, where the nano isn't the only one. */
    group?: string;
    exchanges: Exchange[];
    /** The subagents that have their line here. */
    started?: Subagent[];
    /** The same for coding agents. */
    coding?: CodingSession[];
    services: Service[];
    startingComputer: boolean;
    onOpen: (key: string) => void;
    onToggle: (runId: number, isOpen: boolean) => void;
}

/**
 * One line of a chat: something said, something done, or something that waits for an answer. A chat can
 * have hundreds and changes with every word that comes, so only those that changed are drawn again.
 */
export default memo(function ChatLine({
    line,
    first,
    nano,
    group,
    exchanges,
    started,
    coding,
    services,
    startingComputer,
    onOpen,
    onToggle,
    onReply,
    onJump,
    place,
}: Props) {
    switch (line.kind) {
        case 'said': {
            const part = exchangeIn(line.entry, exchanges);

            return part ? (
                <ExchangeEntry name={line.key} part={part} />
            ) : (
                <Bubble
                    nano={nano}
                    author={group && nano.name}
                    entry={line.entry}
                    first={first}
                    onReply={onReply}
                    onJump={onJump}
                    place={place}
                />
            );
        }
        case 'hidden':
            return <HiddenRuns {...line.entry} />;
        case 'used': {
            const part = exchangeIn({ ...line.use, kind: 'used' }, exchanges);

            if (part) {
                return <ExchangeEntry name={line.key} part={part} />;
            }

            if (coding) {
                return coding.map((session) => <CodingLine key={session.id} session={session} />);
            }

            return started ? (
                started.map((subagent) => <SubagentLine key={subagent.id} subagent={subagent} />)
            ) : (
                <ToolBlock
                    nanoId={nano.id}
                    use={line.use}
                    services={services}
                    asked={line.asked}
                    held={line.waits}
                    working={line.running}
                    startingComputer={startingComputer}
                    onOpen={() => onOpen(line.key)}
                />
            );
        }
        case 'fold':
            return (
                <FoldLine
                    text={line.text}
                    open={line.open}
                    onToggle={() => onToggle(line.runId, line.open)}
                />
            );
        case 'card': {
            if (line.card.person !== null) {
                return <WaitingCard nano={nano} card={line.card} />;
            }

            const note = approvalNote(nano.name, line.card.errand, group);

            return (
                <AnswerCard
                    nano={nano}
                    card={line.card}
                    held={line.held}
                    services={services}
                    note={note}
                />
            );
        }
        case 'pull':
            return <PullCard pull={line.pull} />;
        case 'gap':
            return <p className="chat-note">Some messages in between aren’t shown.</p>;
    }
}, isAsBefore);

/** The line itself, its nano and the work beside it are put together anew each time, from parts that stay the same. */
function isAsBefore(before: Props, next: Props): boolean {
    const names = Object.keys({ ...before, ...next }) as (keyof Props)[];

    return names.every((name) =>
        ['line', 'nano', 'started', 'coding'].includes(name)
            ? isAlike(before[name], next[name])
            : Object.is(before[name], next[name]),
    );
}
