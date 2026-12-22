import Files from '@/components/chat/Files';
import Markdown from '@/components/chat/Markdown';
import Message from '@/components/chat/Message';
import type { Said, SentFile } from '@/lib/types';
import { cn } from '@/lib/utils';

/** Something that was said, by the owner or the nano. */
export function Bubble({ nanoId, entry }: { nanoId: number; entry: Said }) {
    const { by, text, files, trigger, at } = entry;

    if (by === 'assistant') {
        return (
            <Message from="nano" text={text}>
                <Markdown inBubbles text={text} streaming={!at} />
            </Message>
        );
    }

    return trigger === 'recovery' ? (
        <p className="chat-note">The server restarted, so it picked up where it left off.</p>
    ) : (
        <UserBubble nanoId={nanoId} text={text} files={files} />
    );
}

interface UserBubbleProps {
    nanoId: number;
    text: string;
    files: SentFile[];
    /** Whether the nano hasn't read it yet. It's an outline until then. */
    queued?: boolean;
}

export function UserBubble({ nanoId, text, files, queued = false }: UserBubbleProps) {
    return (
        <Message from="owner" text={text} note={queued ? 'Not read yet' : undefined}>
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
