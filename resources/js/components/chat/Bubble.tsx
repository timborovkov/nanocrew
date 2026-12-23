import { ClockIcon } from 'lucide-react';

import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import QuoteLine from '@/components/chat/QuoteLine';
import type { HiddenRuns as Hidden, Nano, Quote, Said, SentFile } from '@/lib/types';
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
    const { key, by, text, files, trigger, routine, at, reply_to: quote } = entry;
    const { onReply } = actions;

    if (by === 'assistant') {
        return (
            // Until it's saved, there's nothing yet to answer...
            <Message
                name={key}
                from="nano"
                text={text}
                label={
                    routine && (
                        <>
                            <ClockIcon aria-hidden="true" className="size-3.5 shrink-0" />
                            <span className="min-w-0 wrap-anywhere">{routine}</span>
                        </>
                    )
                }
                onReply={at && onReply ? () => onReply(entry) : undefined}
            >
                <Markdown inBubbles text={text} streaming={!at} />
            </Message>
        );
    }

    if (trigger === 'recovery') {
        return (
            <p className="chat-note">The server restarted, so it picked up where it left off.</p>
        );
    }

    return routine ? (
        <RoutineStart name={routine} instruction={text} />
    ) : (
        <UserBubble {...actions} name={key} text={text} files={files} quote={quote} />
    );
}

/** Nobody typed this, so it doesn't look like a message. */
function RoutineStart({ name, instruction }: { name: string; instruction: string }) {
    return (
        <details className="chat-note wrap-anywhere">
            <summary className="cursor-pointer rounded-md outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50">
                Routine started: {name}
            </summary>
            <p dir="auto" className="pt-2 whitespace-pre-wrap">
                {instruction}
            </p>
        </details>
    );
}

/** Says that a busy routine did more than the chat shows. */
export function HiddenRuns({ routine, runs }: Hidden) {
    return (
        <p className="chat-note wrap-anywhere">
            {runs === 1 ? '1 earlier run' : `${runs} earlier runs`} of {routine}{' '}
            {runs === 1 ? 'isn’t' : 'aren’t'} shown.
        </p>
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
