import ChatCard from '@/components/chat/ChatCard';
import { cardId } from '@/lib/jump';
import type { Card, Nano } from '@/lib/types';

/** Someone else has to answer. What they're asked is only for them. */
export default function WaitingCard({ nano, card }: { nano: Pick<Nano, 'name'>; card: Card }) {
    const title = `Waiting for ${card.person}`;

    return (
        <ChatCard id={cardId(card.message_id)} label={title} title={title}>
            <p>
                {nano.name} needs {card.person}’s OK for something. You can go on chatting
                meanwhile.
            </p>
        </ChatCard>
    );
}
