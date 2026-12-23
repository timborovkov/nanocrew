import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, HiddenRuns } from '@/components/chat/Bubble';
import type { Actions } from '@/components/chat/Bubble';
import ExchangeEntry from '@/components/chat/ExchangeEntry';
import FoldLine from '@/components/chat/FoldLine';
import HelperLines from '@/components/chat/HelperLines';
import TakeoverCard from '@/components/chat/TakeoverCard';
import ToolBlock from '@/components/chat/ToolBlock';
import WaitingCard from '@/components/chat/WaitingCard';
import type { Line } from '@/lib/activity';
import { wantsTakeover } from '@/lib/screen';
import { approvalNote, exchangeIn, helpersOf } from '@/lib/teamwork';
import type { Exchange, Helper, Service } from '@/lib/types';

interface Props extends Actions {
    line: Line;
    /** The group it's in, where the nano isn't the only one. */
    group?: string;
    exchanges: Exchange[];
    helpers: Helper[];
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
    helpers,
    services,
    startingComputer,
    onOpen,
    onToggle,
    onReply,
    onJump,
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
                />
            );
        }
        case 'hidden':
            return <HiddenRuns {...line.entry} />;
        case 'used': {
            const part = exchangeIn({ ...line.use, kind: 'used' }, exchanges);
            const split = line.use.tool === 'split_off' ? helpersOf(line.use, helpers) : [];

            if (part) {
                return <ExchangeEntry name={line.key} part={part} />;
            }

            return split.length > 0 ? (
                <HelperLines helpers={split} />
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
