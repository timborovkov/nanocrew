import { CircleAlertIcon } from 'lucide-react';
import { Fragment, useState } from 'react';
import type { RefObject } from 'react';

import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, HiddenRuns, UserBubble } from '@/components/chat/Bubble';
import CardLink from '@/components/chat/CardLink';
import DayHeading from '@/components/chat/DayHeading';
import FoldLine from '@/components/chat/FoldLine';
import SignInCard from '@/components/chat/SignInCard';
import TakeoverCard from '@/components/chat/TakeoverCard';
import Timeline from '@/components/chat/Timeline';
import ToolBlock from '@/components/chat/ToolBlock';
import Glyph from '@/components/Glyph';
import { linesOf, passedCard } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import { currentEntries } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { LoadEarlier, useReach } from '@/lib/earlier';
import { useDraft } from '@/lib/feed';
import { useFolding } from '@/lib/folding';
import { answered } from '@/lib/replies';
import type { Answered } from '@/lib/replies';
import { wantsTakeover } from '@/lib/screen';
import { signInsNeeded } from '@/lib/tools';
import type { Chat, Nano, Service } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    services: Service[];
    scroller: RefObject<HTMLDivElement | null>;
    /** Left out while the nano can't be written to. */
    onReply?: (answers: Answered) => void;
}

export default function Conversation({ nano, chat, services, scroller, onReply }: Props) {
    const { cards, queued, error, note } = chat;
    const reach = useReach(chat, currentEntries(chat, useDraft(nano.id)));
    const [folds] = useFolding();
    const [opened, setOpened] = useState<ReadonlySet<number>>(new Set());
    const [kept, setKept] = useState<ReadonlySet<string>>(new Set());

    const { entries, runs, gapsBefore, jump } = reach;
    const lines = linesOf(entries, { cards, runs, folds, opened, kept, gapsBefore });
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
            case 'hidden':
                return <HiddenRuns {...line.entry} />;
            case 'used':
                return (
                    <ToolBlock
                        nanoId={nano.id}
                        use={line.use}
                        services={services}
                        asked={line.asked}
                        held={line.waits}
                        working={line.running}
                        startingComputer={chat.starting_computer}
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
                return wantsTakeover(line.card.questions) ? (
                    <TakeoverCard nano={nano} card={line.card} />
                ) : (
                    <ApprovalCard
                        nano={nano}
                        card={line.card}
                        held={line.held}
                        services={services}
                    />
                );
            case 'gap':
                return <p className="chat-note">Some messages in between aren’t shown.</p>;
        }
    }

    return (
        <>
            {reach.around && <LoadEarlier around={reach.around} />}
            <Timeline
                scroller={scroller}
                loading={reach.loading}
                notice={
                    passed && <CardLink card={passed} count={cards.length} scroller={scroller} />
                }
            >
                {lines.map((line) => (
                    <Fragment key={line.key}>{show(line)}</Fragment>
                ))}
                {signInsNeeded(entries, services).map((service) => (
                    <SignInCard key={service.id} service={service} />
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
                {note && (
                    <p role="status" className="flex gap-2 text-body-sm text-muted-foreground">
                        <CircleAlertIcon aria-hidden="true" className="mt-px size-4 shrink-0" />
                        {note}
                    </p>
                )}
            </Timeline>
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
