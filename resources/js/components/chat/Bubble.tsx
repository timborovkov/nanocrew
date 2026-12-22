import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import QuoteLine from '@/components/chat/QuoteLine';
import type { Nano, Quote, Said, SentFile } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Actions {
    nano: Nano;
    /** Left out while the nano can't be written to. */
    onReply?: (message: Pick<Said, 'key' | 'by' | 'text' | 'files'>) => void;
    /** Go to the message with this key. */
    onJump: (key: string) => void;
}

/** Something that was said, by the owner or the nano. */
export function Bubble({ entry, ...actions }: Actions & { entry: Said }) {
    const { key, by, text, files, trigger, at, reply_to: quote } = entry;
    const { onReply } = actions;

    if (by === 'assistant') {
        return (
            // Until it's saved, there's nothing yet to answer...
            <Message
                name={key}
                from="nano"
                text={text}
                onReply={at && onReply ? () => onReply(entry) : undefined}
            >
                <Markdown inBubbles text={text} streaming={!at} />
            </Message>
        );
    }

    return trigger === 'recovery' ? (
        <p className="chat-note">The server restarted, so it picked up where it left off.</p>
    ) : (
        <UserBubble {...actions} name={key} text={text} files={files} quote={quote} />
    );
}

interface UserBubbleProps extends Actions {
    name: string;
    text: string;
    files: SentFile[];
    quote: Quote | null;
    /** Whether the nano hasn't read it yet. It's an outline until then. */
    queued?: boolean;
}

export function UserBubble({
    nano,
    name,
    text,
    files,
    quote,
    queued = false,
    onReply,
    onJump,
}: UserBubbleProps) {
    return (
        <Message
            name={name}
            from="owner"
            text={text}
            quote={quote && <QuoteLine quote={quote} nano={nano.name} onJump={onJump} />}
            note={queued ? 'Not read yet' : undefined}
            onReply={onReply && (() => onReply({ key: name, by: 'user', text, files }))}
        >
            {files.length > 0 && <Files nanoId={nano.id} files={files} />}
            {text && (
                <p
                    dir="auto"
                    className={cn(
                        'bubble whitespace-pre-wrap',
                        queued && 'bg-transparent text-foreground inset-ring inset-ring-input',
                    )}
                >
                    {text}
                </p>
            )}
        </Message>
    );
}
