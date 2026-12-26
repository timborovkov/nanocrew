import { XIcon } from 'lucide-react';
import type { KeyboardEvent } from 'react';

import { MAX_TEXT } from '@/lib/message';
import type { MessageForm } from '@/lib/message';
import { idsOf, namesIn, whoWrote } from '@/lib/replies';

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
    const names = namesIn(replies, nano);

    return (
        replies.length > 0 && (
            <ol className="max-h-[45dvh] overflow-y-auto overscroll-contain px-2.5 pt-1.5">
                {replies.map((reply, index) => {
                    const quoteId = index === last ? id : `${id}-${index}`;

                    return (
                        <li key={ids[index]}>
                            <div className="group/quote flex items-start gap-2">
                                <p
                                    id={quoteId}
                                    dir="auto"
                                    className="chat-quote line-clamp-2 flex-1"
                                >
                                    <span className="sr-only">
                                        Replying to {whoWrote(reply, nano)}:{' '}
                                    </span>
                                    <QuotedName name={names[index]} />
                                    {reply.text}
                                </p>
                                <button
                                    type="button"
                                    aria-label="Cancel reply"
                                    aria-describedby={quoteId}
                                    className="relative grid size-5 shrink-0 place-items-center rounded-md text-muted-foreground transition-opacity outline-none after:absolute after:-inset-2 hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring pointer-fine:opacity-0 pointer-fine:group-hover/quote:opacity-100"
                                    onClick={() => {
                                        dropReply(index);
                                        onDropped();
                                    }}
                                >
                                    <XIcon className="size-3.5" />
                                </button>
                            </div>
                            {index < last && (
                                <textarea
                                    rows={1}
                                    aria-label="Your answer"
                                    aria-describedby={quoteId}
                                    placeholder="Add an answer"
                                    maxLength={MAX_TEXT}
                                    value={reply.said ?? ''}
                                    onChange={({ target }) =>
                                        rewrite(index, target.value, target.selectionStart)
                                    }
                                    onKeyDown={onKeyDown}
                                    className="block field-sizing-content w-full resize-none bg-transparent pt-1.5 pb-4 text-body-lg outline-none placeholder:text-muted-foreground"
                                />
                            )}
                        </li>
                    );
                })}
            </ol>
        )
    );
}

/** Whose words follow, where that isn't clear. */
export function QuotedName({ name }: { name?: string }) {
    return (
        name && (
            <span aria-hidden="true" className="me-1.5 font-medium">
                {name}
            </span>
        )
    );
}
