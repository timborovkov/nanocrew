import { ArrowUpIcon, AudioLinesIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import type { MessageForm } from '@/lib/message';

interface Props {
    message: MessageForm;
    working: boolean;
    /** Whether there's something the message could wait for. */
    canQueue: boolean;
    /** Called as a message goes, because these buttons go with it. */
    onSend: () => void;
    /** Starts a voice chat, where there can be one. */
    onTalk?: () => void;
}

const LOOK =
    'rounded-full bg-chat-user text-chat-user-foreground hover:bg-chat-user transition-transform not-disabled:hover:scale-105 not-disabled:active:scale-90 disabled:bg-muted disabled:text-muted-foreground disabled:opacity-100';

/** An arrow sends. While there's work going on, words say whether it goes now or waits. */
export default function SendButtons({ message, working, canQueue, onSend, onTalk }: Props) {
    const { isEmpty, canSend, sending, send } = message;

    // With nothing to send yet, its place is free...
    if (onTalk && isEmpty && !sending) {
        return (
            <Button
                size="icon"
                aria-label="Voice chat"
                title="Talk instead of typing"
                className={LOOK}
                onClick={onTalk}
            >
                <AudioLinesIcon />
            </Button>
        );
    }

    // Stop is all there is to do with an empty box then...
    if (working && canQueue && isEmpty && !sending) {
        return null;
    }

    if (!canQueue || isEmpty) {
        return (
            <Button
                type="submit"
                size="icon"
                aria-label="Send"
                disabled={!canSend}
                className={LOOK}
            >
                <ArrowUpIcon />
            </Button>
        );
    }

    return (
        <>
            <Button
                variant="secondary"
                title="Goes when the work is done (Ctrl+Enter)"
                disabled={!canSend}
                className="rounded-full disabled:bg-transparent disabled:text-muted-foreground disabled:opacity-100"
                onClick={() => {
                    send({ queued: true });
                    onSend();
                }}
            >
                Queue
            </Button>
            <Button
                type="submit"
                title="Joins the work that’s going on (Enter)"
                disabled={!canSend}
                className={LOOK}
            >
                Send now
            </Button>
        </>
    );
}
