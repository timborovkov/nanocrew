import { ClockIcon } from 'lucide-react';

import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import type { HiddenRuns as Hidden, Said, SentFile } from '@/lib/types';
import { cn } from '@/lib/utils';

/** Something that was said, by the owner or the nano. */
export function Bubble({ nanoId, entry }: { nanoId: number; entry: Said }) {
    const { by, writer, text, files, forwarded, trigger, routine, at } = entry;

    if (by === 'assistant') {
        return (
            <Message from="nano" text={text} heading={routine && <RoutineName name={routine} />}>
                <Markdown inBubbles text={text} streaming={!at} />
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
            nanoId={nanoId}
            writer={writer}
            text={text}
            files={files}
            forwarded={forwarded}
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

interface UserBubbleProps {
    nanoId: number;
    /** Who wrote it, if that's someone else. */
    writer?: string | null;
    text: string;
    files: SentFile[];
    forwarded?: boolean;
    /** Whether the nano hasn't read it yet. It's an outline until then. */
    queued?: boolean;
}

export function UserBubble({
    nanoId,
    writer,
    text,
    files,
    forwarded = false,
    queued = false,
}: UserBubbleProps) {
    return (
        <Message
            from="owner"
            text={text}
            writer={writer}
            heading={[writer, forwarded && 'Forwarded'].filter(Boolean).join(' · ')}
            note={queued ? 'Not read yet' : undefined}
        >
            {files.length > 0 && <Files nanoId={nanoId} files={files} />}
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
