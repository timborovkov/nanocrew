import type { ReactNode } from 'react';

import MessageActions from '@/components/chat/MessageActions';
import { messageId } from '@/lib/jump';
import { cn } from '@/lib/utils';

interface Props {
    /** Its key in the chat, so something else can point to it. */
    name: string;
    from: 'nano' | 'owner';
    /** What copying it gives, all of it, however many bubbles it's shown in. */
    text: string;
    /** Who wrote it, if that's someone else who uses the nano. */
    writer?: string | null;
    /** Whether it starts a row of messages, apart from what's above it. */
    first?: boolean;
    /** Above the message, such as what it belongs to. */
    heading?: ReactNode;
    /** Above the message: what it answers. */
    quote?: ReactNode;
    /** Under the message, such as whether it was read. */
    note?: string;
    /** Left out where it can't be answered. */
    onReply?: () => void;
    /** One or more elements with the class `bubble`. */
    children: ReactNode;
}

/**
 * One message, on the side of whoever wrote it. `chat.css` joins the corners of messages in a row and
 * sets the space between them, going by `data-from`.
 */
export default function Message({
    name,
    from,
    writer,
    first = false,
    text,
    heading,
    quote,
    note,
    onReply,
    children,
}: Props) {
    const isOwn = from === 'owner';

    return (
        <article
            id={messageId(name)}
            tabIndex={-1}
            aria-label={
                writer ? `Message from ${writer}` : isOwn ? 'Your message' : 'Nano’s message'
            }
            data-from={from}
            data-first={first || undefined}
            className={cn('chat-message group/message', isOwn && 'self-end')}
        >
            {heading && (
                <p
                    className={cn(
                        'mb-1 flex items-center gap-1.5 px-1 text-label wrap-anywhere text-muted-foreground',
                        isOwn && 'justify-end',
                    )}
                >
                    {heading}
                </p>
            )}
            {quote}
            <div className="relative">
                <div className="bubbles">{children}</div>
                <MessageActions text={text} onReply={onReply} />
            </div>
            {note && (
                <p className="mt-1 text-right text-label wrap-anywhere text-muted-foreground">
                    {note}
                </p>
            )}
        </article>
    );
}
