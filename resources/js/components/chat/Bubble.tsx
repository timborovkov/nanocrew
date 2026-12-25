import { ClockIcon } from 'lucide-react';

import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import QuoteLine from '@/components/chat/QuoteLine';
import type { HiddenRuns as Hidden, Nano, Quote, Said, SentFile } from '@/lib/types';
import { cn } from '@/lib/utils';

export interface Actions {
    nano: Pick<Nano, 'id' | 'name'>;
    /** Left out where messages can't be answered. */
    onReply?: (
        message: Pick<Said, 'key' | 'by' | 'writer' | 'text' | 'files' | 'forwarded'>,
    ) => void;
    /** Go to the message with this key. Left out where none answers another. */
    onJump?: (key: string) => void;
    /** Whether someone else, or something, comes right before it. */
    first?: boolean;
}

interface BubbleProps extends Actions {
    entry: Said;
    /** The nano that said it, where there's more than one. */
    author?: string;
}

/** Something that was said, by a person or the nano. */
export function Bubble({ entry, author, ...actions }: BubbleProps) {
    const {
        key,
        by,
        writer,
        text,
        files,
        forwarded,
        trigger,
        routine,
        skill,
        at,
        reply_to: quote,
    } = entry;
    const { onReply } = actions;

    if (by === 'assistant') {
        return (
            <Message
                name={key}
                from="nano"
                label={author && `Message from ${author}`}
                text={text}
                heading={routine && <RoutineName name={routine} />}
                // Until it's saved, there's nothing yet to answer...
                onReply={at && onReply ? () => onReply(entry) : undefined}
            >
                {(text || files.length === 0) && <Markdown inBubbles text={text} streaming={!at} />}
                {files.length > 0 && <Files files={files} />}
            </Message>
        );
    }

    if (routine) {
        return <RoutineStart name={routine} instruction={text} />;
    }

    return trigger === 'recovery' ? (
        <p className="chat-note">The server restarted, so it picked up where it left off.</p>
    ) : (
        <UserBubble
            {...actions}
            name={key}
            writer={writer}
            text={text}
            files={files}
            quote={quote}
            forwarded={forwarded}
            mailed={trigger === 'mail'}
            skill={skill}
        />
    );
}

/** Says that a reply is from a routine, and not to something its owner wrote. */
function RoutineName({ name }: { name: string }) {
    return (
        <>
            <ClockIcon aria-hidden="true" className="size-3.5 shrink-0" />
            <span className="min-w-0 wrap-anywhere">{name}</span>
        </>
    );
}

/** Nobody typed this, so it doesn't look like a message. */
function RoutineStart({ name, instruction }: { name: string; instruction: string }) {
    return (
        <details className="chat-note">
            <summary className="mx-auto w-fit max-w-full cursor-pointer rounded-md px-1.5 outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.75">
                Routine started: {name}
            </summary>
            <p
                dir="auto"
                className="mx-auto w-fit max-w-(--chat-measure) pt-1 text-start whitespace-pre-wrap"
            >
                {instruction}
            </p>
        </details>
    );
}

/** Says that a busy routine did more than the chat shows. */
export function HiddenRuns({ routine, runs }: Hidden) {
    const one = runs === 1;

    return (
        <p className="chat-note">
            {one ? '1 earlier run' : `${runs} earlier runs`} of {routine} {one ? 'isn’t' : 'aren’t'}{' '}
            shown.
        </p>
    );
}

interface UserBubbleProps extends Actions {
    name: string;
    /** Who wrote it, if that's someone else. */
    writer?: string | null;
    text: string;
    files: SentFile[];
    quote: Quote | null;
    forwarded?: boolean;
    /** Whether it came by email. */
    mailed?: boolean;
    /** Whether the nano hasn't read it yet. It's an outline until then. */
    queued?: boolean;
    /** The skill that went along with it. */
    skill?: string | null;
}

export function UserBubble({
    nano,
    first,
    name,
    writer,
    text,
    files,
    quote,
    forwarded = false,
    mailed = false,
    queued = false,
    skill,
    onReply,
    onJump,
}: UserBubbleProps) {
    const notes = [skill && `With the skill ${skill}`, queued && 'Not read yet'].filter(Boolean);

    return (
        <Message
            name={name}
            from="owner"
            text={text}
            label={writer ? `Message from ${writer}` : undefined}
            first={first}
            heading={[first && writer, forwarded && 'Forwarded', mailed && 'By email']
                .filter(Boolean)
                .join(' · ')}
            quote={quote && onJump && <QuoteLine quote={quote} nano={nano.name} onJump={onJump} />}
            note={notes.join(', ')}
            onReply={
                onReply &&
                (() => onReply({ key: name, by: 'user', writer, text, files, forwarded }))
            }
        >
            {files.length > 0 && <Files own files={files} />}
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
