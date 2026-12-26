import ChatCard from '@/components/chat/ChatCard';
import TakeControl from '@/components/computer/TakeControl';
import { Button } from '@/components/ui/button';
import { cardId } from '@/lib/jump';
import { reveal } from '@/lib/reveal';
import type { Card, Nano } from '@/lib/types';
import { useAnswer } from '@/lib/use-answer';
import { useShared } from '@/lib/use-shared';

interface Props {
    nano: Pick<Nano, 'id' | 'name'> & { is_shared?: boolean };
    card: Card;
    /** Who the nano needs this for, if it isn't for itself. */
    note: string | null;
}

/** A nano that needs its owner to do something in its browser. */
export default function TakeoverCard({ nano, card, note }: Props) {
    const { message_id: messageId, questions: asked } = card;
    const isShared = useShared(nano);
    const { answer, sending } = useAnswer(nano.id, messageId, asked);
    const request = asked.map((question) => reveal(String(question.arguments.reason))).join('\n');
    const answers = (
        <>
            <Button variant="secondary" disabled={sending} onClick={(event) => answer(event, true)}>
                I’m done
            </Button>
            <Button variant="ghost" disabled={sending} onClick={(event) => answer(event, false)}>
                Skip
            </Button>
        </>
    );

    return (
        <ChatCard
            id={cardId(messageId)}
            label="Needs you"
            title={`${nano.name} needs you in its browser`}
            actions={
                <>
                    <TakeControl nano={nano} request={request} actions={answers} />
                    {answers}
                </>
            }
        >
            {note && <p>{note}</p>}
            <p>
                Take control, do your part, then press “I’m done”. {nano.name}
                {isShared && ' and everyone in this space'} can use whatever you sign in to, so
                never sign in to Nanocrew there.
            </p>
        </ChatCard>
    );
}
