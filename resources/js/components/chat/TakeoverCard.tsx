import ChatCard from '@/components/chat/ChatCard';
import TakeControl from '@/components/computer/TakeControl';
import { Button } from '@/components/ui/button';
import { reveal } from '@/lib/reveal';
import type { Nano, Question } from '@/lib/types';
import { useAnswer } from '@/lib/use-answer';

interface Props {
    nano: Nano;
    messageId: number | null;
    asked: Question[];
}

/** A nano that needs its owner to do something in its browser. */
export default function TakeoverCard({ nano, messageId, asked }: Props) {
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
            label="Needs you"
            title={`${nano.name} needs you in its browser`}
            actions={
                <>
                    <TakeControl nano={nano} request={request} actions={answers} />
                    {answers}
                </>
            }
        >
            <p>
                Take control, do your part, then press “I’m done”. {nano.name} can use whatever you
                sign in to.
            </p>
        </ChatCard>
    );
}
