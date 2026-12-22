import { CircleAlertIcon } from 'lucide-react';
import { Fragment } from 'react';
import type { RefObject } from 'react';

import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, UserBubble } from '@/components/chat/Bubble';
import DayHeading from '@/components/chat/DayHeading';
import Timeline from '@/components/chat/Timeline';
import ToolBlock from '@/components/chat/ToolBlock';
import Glyph from '@/components/Glyph';
import { isHeld } from '@/lib/approvals';
import { currentEntries } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { useDraft } from '@/lib/feed';
import type { Chat, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    scroller: RefObject<HTMLDivElement | null>;
}

export default function Conversation({ nano, chat, scroller }: Props) {
    const { approvals, queued, working, error } = chat;
    const entries = currentEntries(chat, useDraft(nano.id));
    const headings = dayHeadings(entries);
    const questions = new Map(approvals.map((question) => [question.id, question]));
    // Calls that nobody has to answer, but that wait for the answer to another one in their step...
    const held = new Set(
        entries.filter(
            (entry) => entry.kind === 'used' && isHeld(entry, chat) && !questions.has(entry.id),
        ),
    );

    if (entries.length === 0 && queued.length === 0 && !error) {
        return <Beginning nano={nano} />;
    }

    return (
        <Timeline scroller={scroller}>
            {entries.map((entry) => (
                <Fragment key={entry.key}>
                    <DayHeading text={headings.get(entry.key)} />
                    {entry.kind === 'said' ? (
                        <Bubble nanoId={nano.id} entry={entry} />
                    ) : (
                        <ToolBlock
                            nanoId={nano.id}
                            use={entry}
                            asked={entry.output ? undefined : questions.get(entry.id)}
                            held={held.has(entry)}
                            working={working}
                        />
                    )}
                </Fragment>
            ))}
            {approvals.length > 0 && (
                <ApprovalCard
                    nanoId={nano.id}
                    messageId={chat.approvals_in}
                    asked={approvals}
                    held={held.size}
                    offer={chat.approval_offer}
                />
            )}
            {queued.map(({ id, text, files }) => (
                <UserBubble key={id} nanoId={nano.id} text={text} files={files} queued />
            ))}
            {error && (
                <p role="alert" className="flex gap-2 text-body-sm text-destructive">
                    <CircleAlertIcon aria-hidden="true" className="mt-px size-4 shrink-0" />
                    {error}
                </p>
            )}
        </Timeline>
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
