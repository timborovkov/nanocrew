import { ArrowUpIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import type { MessageForm } from '@/lib/message';

interface Props {
    message: MessageForm;
    working: boolean;
    /** Whether there's something the message could wait for. */
    canQueue: boolean;
}

const OFF = 'disabled:bg-muted disabled:text-muted-foreground disabled:opacity-100';

/** An arrow sends. While there's work going on, words say whether it goes now or waits. */
export default function SendButtons({ message, working, canQueue }: Props) {
    const { isEmpty, canSend, sending, send } = message;

    // Stop is all there is to do with an empty box then...
    if (working && canQueue && isEmpty && !sending) {
        return null;
    }

    if (!canQueue || isEmpty) {
        return (
            <Button type="submit" size="icon" aria-label="Send" disabled={!canSend} className={OFF}>
                {sending ? <Spinner /> : <ArrowUpIcon />}
            </Button>
        );
    }

    return (
        <>
            <Button
                variant="secondary"
                title="Goes when the work is done (Ctrl+Enter)"
                disabled={!canSend}
                className="disabled:bg-transparent disabled:text-muted-foreground disabled:opacity-100"
                onClick={() => send({ queued: true })}
            >
                Queue
            </Button>
            <Button
                type="submit"
                title="Joins the work that’s going on (Enter)"
                disabled={!canSend}
                className={OFF}
            >
                Send now
            </Button>
        </>
    );
}
