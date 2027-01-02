import { QuotedName } from '@/components/chat/Replies';
import QuotedLines from '@/components/chat/QuotedLines';
import { whoWrote } from '@/lib/replies';
import type { Quote } from '@/lib/types';

interface Props {
    quote: Quote;
    /** What the nano is called. */
    nano: string;
    /** Whose words they are, where that isn't clear. */
    name?: string;
    /** Left out where it isn't on the page. */
    onJump?: (key: string) => void;
}

/** What a message answers, right above the answer. Pressing it goes there. */
export default function QuoteLine({ quote, nano, name, onJump }: Props) {
    const { key, original, lines } = quote;

    if (lines) {
        return <QuotedLines lines={lines} />;
    }

    if (!original) {
        return <p className="chat-quote">The message this answers was removed.</p>;
    }

    const content = (
        <span dir="auto" className="line-clamp-2">
            <span className="sr-only">In reply to {whoWrote(original, nano)}: </span>
            <QuotedName name={name} />
            {original.text}
        </span>
    );

    return onJump ? (
        <button
            type="button"
            className="chat-quote relative block max-w-full text-start outline-none pointer-coarse:after:absolute pointer-coarse:after:inset-x-0 pointer-coarse:after:-inset-y-2 hover:border-current focus-visible:ring-2 focus-visible:ring-ring"
            onClick={() => onJump(key)}
        >
            {content}
        </button>
    ) : (
        <p className="chat-quote">{content}</p>
    );
}
