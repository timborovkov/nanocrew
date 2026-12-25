import type { ReactNode } from 'react';

import MessageActions from '@/components/chat/MessageActions';
import MessageMenu from '@/components/chat/MessageMenu';
import { ListenNote } from '@/components/chat/Listen';
import { messageId } from '@/lib/jump';
import { cn } from '@/lib/utils';

interface Props {
    /** Its key in the chat, so something else can point to it. */
    name: string;
    /** A peer is another nano, whose words came into this nano's chat. */
    from: 'nano' | 'owner' | 'peer';
    /** What a screen reader calls it, when that isn't plain from the side it's on. */
    label?: string;
    /** What copying it gives, all of it, however many parts it's shown in. */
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
    /** Left out where it can't be answered. */
    onReply?: () => void;
    /** Where it can be read aloud from, such as `/nanos/1`. Left out where that makes no sense. */
    place?: string;
    /** One or more elements with the class `bubble`, or `passage` for a nano's. */
    children: ReactNode;
}

/**
 * One message, on the side of whoever wrote it. `chat.css` gives it its look and the space around
 * it, going by `data-from`.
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
    onReply,
    place,
    children,
}: Props) {
    const isOwn = from === 'owner';
    const reading = place ? { place, key: name } : undefined;

    return (
        <article
            id={messageId(name)}
            tabIndex={-1}
            aria-label={label ?? (isOwn ? 'Your message' : 'Nano’s message')}
            data-from={from}
            data-first={first || undefined}
            data-enter={isNew || undefined}
            data-aloud={place !== undefined || undefined}
            className={cn('chat-message group/message', isOwn && 'self-end')}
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
                <MessageMenu text={text} isMarkdown={!isOwn} onReply={onReply} reading={reading}>
                    <div className="bubbles">{children}</div>
                </MessageMenu>
                <MessageActions text={text} onReply={onReply} reading={reading} />
            </div>
            {place && <ListenNote place={place} name={name} />}
            {note && (
                <p
                    className={cn(
                        'chat-below mt-1 px-1 text-label wrap-anywhere text-muted-foreground',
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
