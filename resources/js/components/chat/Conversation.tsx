import { useEffect, useRef } from 'react';

import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, UserBubble } from '@/components/chat/Bubble';
import ToolBlock from '@/components/chat/ToolBlock';
import { currentEntries } from '@/lib/chat';
import { useDraft } from '@/lib/feed';
import type { Chat, Nano } from '@/lib/types';

/** How close to the end still counts as reading the latest messages. */
const NEAR_END = 120;

export default function Conversation({ nano, chat }: { nano: Nano; chat: Chat }) {
    const entries = currentEntries(chat, useDraft(nano.id));
    const waiting = new Set(chat.approvals.map(({ id }) => id));
    const scroller = useRef<HTMLDivElement>(null);
    const content = useRef<HTMLDivElement>(null);

    useEffect(() => {
        const box = scroller.current;
        const inner = content.current;

        if (!box || !inner) {
            return undefined;
        }

        let following = true;
        let end = box.scrollHeight;

        // Measured from the end as it was, because more may have arrived since they scrolled...
        const onScroll = () => {
            following = end - box.scrollTop - box.clientHeight < NEAR_END;
        };

        // New text pushes the end down. Follow it, unless they scrolled up to read...
        const observer = new ResizeObserver(() => {
            end = box.scrollHeight;

            if (following) {
                box.scrollTop = end;
            }
        });

        box.addEventListener('scroll', onScroll, { passive: true });
        observer.observe(inner);

        return () => {
            box.removeEventListener('scroll', onScroll);
            observer.disconnect();
        };
    }, []);

    return (
        <div ref={scroller} className="min-h-0 flex-1 overflow-y-auto">
            <div ref={content} className="mx-auto max-w-3xl space-y-4 px-4 py-6">
                {entries.length === 0 && chat.queued.length === 0 && (
                    <p className="py-16 text-center text-body text-muted-foreground">
                        Say hello, or give {nano.name} something to do.
                    </p>
                )}
                {entries.map((entry) =>
                    entry.kind === 'said' ? (
                        <Bubble key={entry.key} entry={entry} />
                    ) : (
                        <ToolBlock
                            key={entry.key}
                            nanoId={nano.id}
                            use={entry}
                            waiting={!entry.output && waiting.has(entry.id)}
                            working={chat.working}
                        />
                    ),
                )}
                {waiting.size > 0 && (
                    <ApprovalCard
                        nanoId={nano.id}
                        messageId={chat.approvals_in}
                        calls={[...waiting]}
                        commands={entries.every(
                            (entry) =>
                                entry.kind !== 'used' ||
                                entry.output !== null ||
                                !waiting.has(entry.id) ||
                                entry.tool === 'run_command',
                        )}
                    />
                )}
                {chat.error && (
                    <p role="alert" className="text-body text-destructive">
                        {chat.error}
                    </p>
                )}
                {chat.queued.map(({ id, text }) => (
                    <UserBubble key={id} text={text} queued />
                ))}
            </div>
        </div>
    );
}
