import type { ReactNode } from 'react';

import CopyButton from '@/components/chat/CopyButton';
import { cn } from '@/lib/utils';

interface Props {
    from: 'nano' | 'owner';
    /** What copying it gives, all of it, however many bubbles it's shown in. */
    text: string;
    /** Who wrote it, if that's someone else who uses the nano. */
    writer?: string | null;
    /** Above the message, such as what it belongs to. */
    heading?: ReactNode;
    /** Under the message, such as whether it was read. */
    note?: string;
    /** One or more elements with the class `bubble`. */
    children: ReactNode;
}

/**
 * One message, on the side of whoever wrote it. `chat.css` joins the corners of messages in a row and
 * sets the space between them, going by `data-from`.
 */
export default function Message({ from, writer, text, heading, note, children }: Props) {
    const isOwn = from === 'owner';

    return (
        <article
            aria-label={writer ? `Message from ${writer}` : isOwn ? 'Your message' : 'Reply'}
            data-from={from}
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
            <div className="relative">
                <div className="bubbles">{children}</div>
                {text && (
                    <CopyButton
                        label="Copy message"
                        read={() => text}
                        className="chat-copy absolute bottom-1 pointer-coarse:-bottom-0.5 pointer-fine:opacity-0 pointer-fine:group-hover/message:opacity-100"
                    />
                )}
            </div>
            {note && <p className="mt-1 text-right text-label text-muted-foreground">{note}</p>}
        </article>
    );
}
