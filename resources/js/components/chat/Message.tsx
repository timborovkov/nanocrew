import type { ReactNode } from 'react';

import MessageActions from '@/components/chat/MessageActions';
import MessageMenu from '@/components/chat/MessageMenu';
import SelectionReply from '@/components/chat/SelectionReply';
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
    /** Under the message, such as whether it was read. */
    note?: string;
    /** Says its note only once it has lasted, because it's often over at once. */
    noteLater?: boolean;
    /** Whether it just came, so it moves into its place. */
    isNew?: boolean;
    /** Left out where it can't be answered. `part` is what they picked in it, if they did. */
    onReply?: (part?: string) => void;
    /** Where it can be read aloud from, such as `/nanos/1`. Left out where that makes no sense. */
    place?: string;
    /** One or more elements with the class `bubble`, or `passage` for a nano's. */
    children: ReactNode;
}

interface NoteProps {
    isOwn: boolean;
    isLate: boolean;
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
            data-actions={Boolean(text || onReply) || undefined}
            data-aloud={place !== undefined || undefined}
            className={cn('chat-message group/message', isOwn && 'self-end')}
        >
            <Heading isOwn={isOwn}>{heading}</Heading>
            <div className="relative" data-selectable={onReply && name}>
                <MessageMenu text={text} isMarkdown={!isOwn} onReply={onReply} reading={reading}>
                    <div className="bubbles">{children}</div>
                </MessageMenu>
                {onReply && (
                    <SelectionReply name={name} text={text} isMarkdown={!isOwn} onReply={onReply} />
                )}
                <MessageActions text={text} onReply={onReply} reading={reading} />
            </div>
            {place && <ListenNote place={place} name={name} />}
            <Note isOwn={isOwn} isLate={noteLater}>
                {note}
            </Note>
        </article>
    );
}

/** Below a message, such as why it wasn't read. */
function Note({ isOwn, isLate, children }: NoteProps) {
    return (
        children && (
            <p
                className={cn(
                    'chat-below mt-1 px-1 text-label wrap-anywhere text-muted-foreground',
                    isOwn && 'text-right',
                    isLate && 'after-a-while',
                )}
            >
                {children}
            </p>
        )
    );
}

/** Above a message, such as what it belongs to. */
function Heading({ isOwn, children }: { isOwn: boolean; children: ReactNode }) {
    return (
        children && (
            <p
                className={cn(
                    'mb-1 flex max-w-full items-center gap-1.5 px-1 text-label wrap-anywhere text-muted-foreground',
                    isOwn && 'justify-end',
                )}
            >
                {children}
            </p>
        )
    );
}
