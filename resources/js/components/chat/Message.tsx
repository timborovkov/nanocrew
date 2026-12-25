import type { ReactNode } from 'react';

import MessageActions from '@/components/chat/MessageActions';
import { ListenNote } from '@/components/chat/Listen';
import { tint } from '@/lib/colors';
import { messageId } from '@/lib/jump';
import { cn } from '@/lib/utils';

interface Props {
    /** Its key in the chat, so something else can point to it. */
    name: string;
    /** A peer is another nano, whose words came into this nano's chat. */
    from: 'nano' | 'owner' | 'peer';
    /** What a screen reader calls it, when that isn't plain from the side it's on. */
    label?: string;
    /** What copying it gives, all of it, however many bubbles it's shown in. */
    text: string;
    /** Whether it starts a row of messages, apart from what's above it. */
    first?: boolean;
    /** Above the message, such as what it belongs to. */
    heading?: ReactNode;
    /** Above the message: what it answers. */
    quote?: ReactNode;
    /** Under the message, such as whether it was read. */
    note?: string;
    /** Says its note only once it has lasted, because it's often over at once. */
    noteLater?: boolean;
    /** Whether it just came, so it moves into its place. */
    isNew?: boolean;
    /** The colour of the nano that says it, where there are several. */
    color?: string;
    /** Left out where it can't be answered. */
    onReply?: () => void;
    /** Where it can be read aloud from, such as `/nanos/1`. Left out where that makes no sense. */
    place?: string;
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
    label,
    first = false,
    text,
    heading,
    quote,
    note,
    noteLater = false,
    isNew = false,
    color,
    onReply,
    place,
    children,
}: Props) {
    const isOwn = from === 'owner';

    return (
        <article
            id={messageId(name)}
            tabIndex={-1}
            aria-label={label ?? (isOwn ? 'Your message' : 'Nano’s message')}
            data-from={from}
            data-first={first || undefined}
            data-enter={isNew || undefined}
            data-aloud={place !== undefined || undefined}
            style={color ? tint(color) : undefined}
            className={cn(
                'chat-message group/message',
                isOwn && 'self-end',
                color && 'tinted-words',
            )}
        >
            {heading && (
                <p
                    className={cn(
                        'mb-1 flex max-w-full items-center gap-1.5 px-1 text-label wrap-anywhere text-muted-foreground',
                        isOwn && 'justify-end',
                    )}
                >
                    {heading}
                </p>
            )}
            {quote}
            <div className="relative">
                <div className="bubbles">{children}</div>
                <MessageActions text={text} onReply={onReply} place={place} name={name} />
            </div>
            {place && <ListenNote place={place} name={name} />}
            {note && (
                <p
                    className={cn(
                        'mt-1 px-1 text-label wrap-anywhere text-muted-foreground',
                        isOwn && 'text-right',
                        noteLater && 'after-a-while',
                    )}
                >
                    {note}
                </p>
            )}
        </article>
    );
}
