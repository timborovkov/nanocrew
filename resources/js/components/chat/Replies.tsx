import type { KeyboardEvent } from 'react';

import ReplyChip from '@/components/chat/ReplyChip';
import { MAX_TEXT } from '@/lib/message';
import type { MessageForm } from '@/lib/message';
import { idsOf } from '@/lib/replies';
import type { Reply } from '@/lib/replies';

interface Props {
    /** The ID of the one that's answered in the box below. */
    id: string;
    message: MessageForm;
    /** What the nano is called. */
    nano: string;
    onKeyDown: (event: KeyboardEvent) => void;
    /** Called when one is gone, with the button that was pressed. */
    onDropped: () => void;
}

/** What the message being written answers. Every one but the last has its answer under it. */
export default function Replies({ id, message, nano, onKeyDown, onDropped }: Props) {
    const { replies, rewrite, dropReply } = message;
    const last = replies.length - 1;
    const ids = idsOf(replies);
    const chipId = (index: number) => (index === last ? id : `${id}-${index}`);
    const chip = (reply: Reply, index: number) => (
        <ReplyChip
            id={chipId(index)}
            reply={reply}
            nano={nano}
            onCancel={() => {
                dropReply(index);
                onDropped();
            }}
        />
    );
    const current = replies[last];

    return (
        <>
            {last > 0 && (
                <ol className="mb-1 max-h-[35dvh] space-y-1 overflow-y-auto overscroll-contain border-b pb-1">
                    {replies.slice(0, last).map((reply, index) => (
                        <li key={ids[index]}>
                            {chip(reply, index)}
                            <textarea
                                rows={1}
                                aria-label="Your answer"
                                aria-describedby={chipId(index)}
                                placeholder="Answered with the next one"
                                maxLength={MAX_TEXT}
                                value={reply.said ?? ''}
                                onChange={({ target }) =>
                                    rewrite(index, target.value, target.selectionStart)
                                }
                                onKeyDown={onKeyDown}
                                className="block field-sizing-content max-h-40 w-full resize-none bg-transparent px-2.5 pb-1.5 text-body-lg outline-none placeholder:text-muted-foreground"
                            />
                        </li>
                    ))}
                </ol>
            )}
            {current && chip(current, last)}
        </>
    );
}
