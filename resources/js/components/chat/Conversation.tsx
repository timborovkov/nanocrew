import { ArrowUpIcon, CircleAlertIcon } from 'lucide-react';
import { Fragment, useState } from 'react';
import type { RefObject } from 'react';

import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, UserBubble } from '@/components/chat/Bubble';
import DayHeading from '@/components/chat/DayHeading';
import FoldLine from '@/components/chat/FoldLine';
import Timeline from '@/components/chat/Timeline';
import ToolBlock from '@/components/chat/ToolBlock';
import Glyph from '@/components/Glyph';
import { Button } from '@/components/ui/button';
import { linesOf, passedCard } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import { currentEntries } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { LoadEarlier, useReach } from '@/lib/earlier';
import { useDraft } from '@/lib/feed';
import { useFolding } from '@/lib/folding';
import { cardId, jumpTo } from '@/lib/jump';
import { answered } from '@/lib/replies';
import type { Answered } from '@/lib/replies';
import type { Chat, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    scroller: RefObject<HTMLDivElement | null>;
    /** Left out while the nano can't be written to. */
    onReply?: (answers: Answered) => void;
}

export default function Conversation({ nano, chat, scroller, onReply }: Props) {
    const { cards, queued, error } = chat;
    const reach = useReach(chat, currentEntries(chat, useDraft(nano.id)));
    const [folds] = useFolding();
    const [opened, setOpened] = useState<ReadonlySet<number>>(new Set());
    const [kept, setKept] = useState<ReadonlySet<string>>(new Set());

    const { entries, runs, gapBefore, jump } = reach;
    const lines = linesOf(entries, { cards, runs, folds, opened, kept, gapBefore });
    const headings = dayHeadings(entries);
    const passed = queued.length > 0 ? cards[0] : passedCard(lines);
    const actions = {
        nano,
        onJump: jump,
        onReply:
            onReply && ((message: Parameters<typeof answered>[0]) => onReply(answered(message))),
    };

    function toggle(runId: number, isOpen: boolean) {
        const others = [...opened].filter((id) => id !== runId);

        setOpened(new Set(isOpen ? others : [...others, runId]));

        // Folding it puts away what someone looked into as well...
        if (isOpen) {
            setKept(new Set([...kept].filter((key) => !key.startsWith(`${runId}/`))));
        }
    }

    if (entries.length === 0 && queued.length === 0 && !error) {
        return <Beginning nano={nano} />;
    }

    function show(line: Line) {
        switch (line.kind) {
            case 'said':
                return (
                    <>
                        <DayHeading text={headings.get(line.key)} />
                        <Bubble {...actions} entry={line.entry} />
                    </>
                );
            case 'used':
                return (
                    <ToolBlock
                        nanoId={nano.id}
                        use={line.use}
                        asked={line.asked}
                        held={line.waits}
                        working={line.running}
                        onOpen={() => setKept((keys) => new Set([...keys, line.key]))}
                    />
                );
            case 'fold':
                return (
                    <FoldLine
                        text={line.text}
                        open={line.open}
                        onToggle={() => toggle(line.runId, line.open)}
                    />
                );
            case 'card':
                return <ApprovalCard nanoId={nano.id} card={line.card} held={line.held} />;
            case 'gap':
                return <p className="chat-note">Some messages in between aren’t shown.</p>;
        }
    }

    return (
        <>
            {reach.around && <LoadEarlier around={reach.around} />}
            <Timeline scroller={scroller} loading={reach.loading}>
                {lines.map((line) => (
                    <Fragment key={line.key}>{show(line)}</Fragment>
                ))}
                {queued.map(({ key, text, files, reply_to: quote }) => (
                    <UserBubble
                        {...actions}
                        key={key}
                        name={key}
                        text={text}
                        files={files}
                        quote={quote}
                        queued
                    />
                ))}
                {error && (
                    <p role="alert" className="flex gap-2 text-body-sm text-destructive">
                        <CircleAlertIcon aria-hidden="true" className="mt-px size-4 shrink-0" />
                        {error}
                    </p>
                )}
            </Timeline>
            {passed && (
                <div className="chat-column pb-2">
                    <Button
                        variant="ghost"
                        size="sm"
                        className="text-warning hover:text-warning"
                        onClick={() => jumpTo(cardId(passed.message_id))}
                    >
                        <ArrowUpIcon />
                        {cards.length === 1
                            ? 'Something waits for your OK'
                            : `${cards.length} things wait for your OK`}
                    </Button>
                </div>
            )}
        </>
    );
}

function Beginning({ nano }: { nano: Nano }) {
    return (
        <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
            <Glyph seed={nano.glyph} color={nano.color} className="size-12" />
            <p className="max-w-xs text-body text-muted-foreground">
                Say hello, or give {nano.name} something to do.
            </p>
        </div>
    );
}
