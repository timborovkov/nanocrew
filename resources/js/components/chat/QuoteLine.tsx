import { ReplyIcon } from 'lucide-react';

import { quoteText } from '@/lib/replies';
import type { Quote } from '@/lib/types';

interface Props {
    quote: Quote;
    /** What the nano is called. */
    nano: string;
    /** Left out where it isn't on the page. */
    onJump?: (key: string) => void;
}

/** The message another one answers, in one line above it. Pressing it goes there. */
export default function QuoteLine({ quote, nano, onJump }: Props) {
    const content = (
        <>
            <ReplyIcon aria-hidden="true" className="size-3 shrink-0" />
            <span
                dir="auto"
                className={quote.original?.is_part ? 'line-clamp-2 text-start' : 'truncate'}
            >
                <span className="sr-only">In reply to </span>
                {quoteText(quote, nano)}
            </span>
        </>
    );

    return quote.original && onJump ? (
        <button
            type="button"
            className="chat-quote relative rounded-sm outline-none after:absolute after:inset-x-0 after:-inset-y-1 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:after:-inset-y-3"
            onClick={() => onJump(quote.key)}
        >
            {content}
        </button>
    ) : (
        <p className="chat-quote">{content}</p>
    );
}
