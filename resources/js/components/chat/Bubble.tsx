// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import type { ReactNode } from 'react';

import CopyButton from '@/components/chat/CopyButton';
import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import type { Said, SentFile } from '@/lib/types';
import { cn } from '@/lib/utils';

export function Bubble({ nanoId, entry }: { nanoId: number; entry: Said }) {
    if (entry.trigger === 'recovery' && entry.by === 'user') {
        return (
            <p className="py-2 text-center text-label text-muted-foreground">
                The server restarted, so it picked up where it left off.
            </p>
        );
    }

    if (entry.by === 'user') {
        return <UserBubble nanoId={nanoId} text={entry.text} files={entry.files} />;
    }

    return (
        <Row text={entry.text} className="mr-auto">
            <div className="max-w-full min-w-0 rounded-2xl bg-muted px-4 py-2.5 text-body-lg">
                <Markdown text={entry.text} streaming={!entry.at} />
            </div>
        </Row>
    );
}

interface UserBubbleProps {
    nanoId: number;
    text: string;
    files: SentFile[];
    queued?: boolean;
}

export function UserBubble({ nanoId, text, files, queued = false }: UserBubbleProps) {
    return (
        <div className={cn('flex flex-col items-end gap-2', queued && 'opacity-60')}>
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
