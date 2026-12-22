import type { Said } from '@/lib/types';

export function Bubble({ entry }: { entry: Said }) {
    if (entry.trigger === 'recovery' && entry.by === 'user') {
        return (
            <p className="text-center text-label text-muted-foreground">
                The server restarted, so it picked up where it left off.
            </p>
        );
    }

    return entry.by === 'user' ? (
        <UserBubble text={entry.text} />
    ) : (
        <p className="w-fit max-w-[85%] rounded-2xl bg-muted px-4 py-2.5 text-body-lg break-words whitespace-pre-wrap">
            {entry.text}
        </p>
    );
}

export function UserBubble({ text, queued = false }: { text: string; queued?: boolean }) {
    return (
        <div className="ml-auto w-fit max-w-[85%]">
            <p
                className={`rounded-2xl bg-chat-user px-4 py-2.5 text-body-lg break-words whitespace-pre-wrap text-chat-user-foreground ${queued ? 'opacity-60' : ''}`}
            >
                {text}
            </p>
        </div>
    );
}
