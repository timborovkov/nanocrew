import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, HiddenRuns } from '@/components/chat/Bubble';
import type { Actions } from '@/components/chat/Bubble';
import ExchangeEntry from '@/components/chat/ExchangeEntry';
import FoldLine from '@/components/chat/FoldLine';
import SubagentLine from '@/components/chat/SubagentLine';
import TakeoverCard from '@/components/chat/TakeoverCard';
import ToolBlock from '@/components/chat/ToolBlock';
import WaitingCard from '@/components/chat/WaitingCard';
import type { Line } from '@/lib/activity';
import { wantsTakeover } from '@/lib/screen';
import { approvalNote, exchangeIn } from '@/lib/teamwork';
import type { Exchange, Service, Subagent } from '@/lib/types';

interface Props extends Actions {
    line: Line;
    /** The group it's in, where the nano isn't the only one. */
    group?: string;
    exchanges: Exchange[];
    /** The subagents that have their line here. Only these, or each line would be drawn again with every word. */
    started?: Subagent[];
    services: Service[];
    startingComputer: boolean;
    onOpen: (key: string) => void;
    onToggle: (runId: number, isOpen: boolean) => void;
}

/** One line of a chat: something said, something done, or something that waits for an answer. */
export default function ChatLine({
    line,
    first,
    nano,
    group,
    exchanges,
    started,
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

            return wantsTakeover(line.card.questions) ? (
                <TakeoverCard nano={nano} card={line.card} note={note} />
            ) : (
                <ApprovalCard
                    nano={nano}
                    card={line.card}
                    held={line.held}
                    services={services}
                    note={note}
                />
            );
        }
        case 'gap':
            return <p className="chat-note">Some messages in between aren’t shown.</p>;
    }
}
