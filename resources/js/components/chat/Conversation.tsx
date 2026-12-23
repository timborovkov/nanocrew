// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { ArrowDownIcon } from 'lucide-react';
import { Fragment, useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';

import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, HiddenRuns, UserBubble } from '@/components/chat/Bubble';
import SignInCard from '@/components/chat/SignInCard';
import ToolBlock from '@/components/chat/ToolBlock';
import WaitingCard from '@/components/chat/WaitingCard';
import { Button } from '@/components/ui/button';
import { isHeld } from '@/lib/approvals';
import { currentEntries } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { useDraft } from '@/lib/feed';
import { signInsNeeded } from '@/lib/tools';
import type { Chat, Nano, Service } from '@/lib/types';
import { cn } from '@/lib/utils';

/** How close to the end still counts as reading the latest messages. */
const NEAR_END = 120;

interface Props {
    nano: Nano;
    chat: Chat;
    services: Service[];
    scroller: RefObject<HTMLDivElement | null>;
}

export default function Conversation({ nano, chat, services, scroller }: Props) {
    const entries = currentEntries(chat, useDraft(nano.id));
    const headings = dayHeadings(entries);
    const waiting = new Map(chat.approvals.map((asked) => [asked.id, asked]));
    const held = new Set(
        entries.filter(
            (entry) => entry.kind === 'used' && isHeld(entry, chat) && !waiting.has(entry.id),
        ),
    );
    const content = useRef<HTMLDivElement>(null);
    const [atEnd, setAtEnd] = useState(true);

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
            setAtEnd(following);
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
        observer.observe(box);

        return () => {
            box.removeEventListener('scroll', onScroll);
            observer.disconnect();
        };
    }, [scroller]);

    return (
        <div className="relative min-h-0 flex-1">
            <div ref={scroller} className="h-full overflow-y-auto">
                <div
                    ref={content}
                    className="flex flex-col gap-2 px-4 pt-(--chat-top-clearance) pb-12 md:px-[max(1.75rem,calc((100%-60rem)/2))]"
                >
                    {entries.length === 0 && chat.queued.length === 0 && (
                        <p className="py-16 text-center text-body text-muted-foreground">
                            Say hello, or give {nano.name} something to do.
                        </p>
                    )}
                    {entries.map((entry) => (
                        <Fragment key={entry.key}>
                            {headings.has(entry.key) && (
                                <h2 className="mt-5 mb-1 text-center text-label text-muted-foreground select-none first:mt-0">
                                    {headings.get(entry.key)}
                                </h2>
                            )}
                            {entry.kind === 'said' && <Bubble nanoId={nano.id} entry={entry} />}
                            {entry.kind === 'hidden' && <HiddenRuns {...entry} />}
                            {entry.kind === 'used' && (
                                <ToolBlock
                                    nanoId={nano.id}
                                    use={entry}
                                    services={services}
                                    asked={entry.output ? undefined : waiting.get(entry.id)}
                                    held={held.has(entry)}
                                    working={chat.working}
                                />
                            )}
                        </Fragment>
                    ))}
                    {waiting.size > 0 && (
                        <ApprovalCard
                            nano={nano}
                            messageId={chat.approvals_in}
                            asked={chat.approvals}
                            held={held.size}
                            offer={chat.approval_offer}
                            services={services}
                        />
                    )}
                    {chat.waiting_for && <WaitingCard nano={nano} person={chat.waiting_for} />}
                    {signInsNeeded(entries, services).map((service) => (
                        <SignInCard key={service.id} service={service} />
                    ))}
                    {chat.queued.map(({ id, writer, text, files }) => (
                        <UserBubble
                            key={id}
                            nanoId={nano.id}
                            writer={writer}
                            text={text}
                            files={files}
                            queued
                        />
                    ))}
                    {chat.error && (
                        <p role="alert" className="py-1 text-body text-destructive">
                            {chat.error}
                        </p>
                    )}
                </div>
            </div>
            <Button
                variant="floating"
                size="icon-lg"
                aria-label="Jump to latest"
                aria-hidden={atEnd}
                tabIndex={atEnd ? -1 : 0}
                onClick={() => scroller.current?.scrollTo({ top: scroller.current.scrollHeight })}
                className={cn(
                    'absolute bottom-11 left-1/2 z-10 -translate-x-1/2 transition-opacity',
                    atEnd && 'pointer-events-none opacity-0',
                )}
            >
                <ArrowDownIcon />
            </Button>
        </div>
    );
}
