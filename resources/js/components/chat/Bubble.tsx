// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { ClockIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import CopyButton from '@/components/chat/CopyButton';
import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import type { HiddenRuns as Hidden, Said, SentFile } from '@/lib/types';
import { cn } from '@/lib/utils';

export function Bubble({ nanoId, entry }: { nanoId: number; entry: Said }) {
    if (entry.trigger === 'recovery' && entry.by === 'user') {
        return (
            <p className="py-2 text-center text-label text-muted-foreground">
                The server restarted, so it picked up where it left off.
            </p>
        );
    }

    if (entry.routine && entry.by === 'user') {
        return <RoutineStart name={entry.routine} instruction={entry.text} />;
    }

    if (entry.by === 'user') {
        return (
            <UserBubble
                nanoId={nanoId}
                writer={entry.writer}
                text={entry.text}
                files={entry.files}
            />
        );
    }

    return (
        <Row text={entry.text} className="mr-auto">
            <div className="max-w-full min-w-0 rounded-2xl bg-muted px-4 py-2.5 text-body-lg">
                {entry.routine && (
                    <p className="flex items-center gap-1.5 pb-1 text-label text-muted-foreground">
                        <ClockIcon aria-hidden className="size-3.5 shrink-0" />
                        <span className="min-w-0 wrap-anywhere">{entry.routine}</span>
                    </p>
                )}
                <Markdown text={entry.text} streaming={!entry.at} />
            </div>
        </Row>
    );
}

/** Nobody typed this, so it doesn't look like a message. */
function RoutineStart({ name, instruction }: { name: string; instruction: string }) {
    return (
        <details className="mx-auto max-w-full py-2 text-center text-label text-muted-foreground md:max-w-[36rem]">
            <summary className="cursor-pointer rounded-md wrap-anywhere outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50">
                Routine started: {name}
            </summary>
            <p dir="auto" className="pt-2 wrap-anywhere whitespace-pre-wrap">
                {instruction}
            </p>
        </details>
    );
}

/** Says that a busy routine did more than the chat shows. */
export function HiddenRuns({ routine, runs }: Hidden) {
    return (
        <p className="py-2 text-center text-label wrap-anywhere text-muted-foreground">
            {runs === 1 ? '1 earlier run' : `${runs} earlier runs`} of {routine}{' '}
            {runs === 1 ? 'isn’t' : 'aren’t'} shown.
        </p>
    );
}

interface UserBubbleProps {
    nanoId: number;
    /** Who wrote it, if that's someone else. */
    writer?: string | null;
    text: string;
    files: SentFile[];
    queued?: boolean;
}

export function UserBubble({ nanoId, writer, text, files, queued = false }: UserBubbleProps) {
    return (
        <div className={cn('flex flex-col items-end gap-2', queued && 'opacity-60')}>
            {writer && (
                <span className="-mb-1 max-w-full px-1 text-label wrap-anywhere text-muted-foreground">
                    {writer}
                </span>
            )}
            {files.length > 0 && <Files nanoId={nanoId} files={files} />}
            {text && (
                <Row text={text} className="flex-row-reverse">
                    <p
                        dir="auto"
                        className="min-w-0 rounded-2xl bg-chat-user px-4 py-2.5 text-body-lg wrap-anywhere whitespace-pre-wrap text-chat-user-foreground"
                    >
                        {text}
                    </p>
                </Row>
            )}
            {queued && <span className="text-label text-muted-foreground">Not read yet</span>}
        </div>
    );
}

/** A message with its actions beside it. They show on hover, or always where there is none. */
function Row({
    text,
    className,
    children,
}: {
    text: string;
    className: string;
    children: ReactNode;
}) {
    return (
        <div
            className={cn(
                'group/message flex w-fit max-w-full items-center gap-1 md:max-w-[min(88%,43rem)]',
                className,
            )}
        >
            {children}
            <CopyButton
                label="Copy message"
                read={() => text}
                className="shrink-0 self-end pointer-fine:opacity-0 pointer-fine:group-hover/message:opacity-100"
            />
        </div>
    );
}
