import { CircleAlertIcon } from 'lucide-react';
import { Fragment } from 'react';
import type { RefObject } from 'react';

import ApprovalCard from '@/components/chat/ApprovalCard';
import { Bubble, HiddenRuns, UserBubble } from '@/components/chat/Bubble';
import DayHeading from '@/components/chat/DayHeading';
import SignInCard from '@/components/chat/SignInCard';
import TakeoverCard from '@/components/chat/TakeoverCard';
import Timeline from '@/components/chat/Timeline';
import ToolBlock from '@/components/chat/ToolBlock';
import Glyph from '@/components/Glyph';
import { isHeld } from '@/lib/approvals';
import { currentEntries } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { useDraft } from '@/lib/feed';
import { wantsTakeover } from '@/lib/screen';
import { signInsNeeded } from '@/lib/tools';
import type { Chat, Nano, Service } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    services: Service[];
    scroller: RefObject<HTMLDivElement | null>;
}

export default function Conversation({ nano, chat, services, scroller }: Props) {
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
                    {entry.kind === 'said' && <Bubble nanoId={nano.id} entry={entry} />}
                    {entry.kind === 'hidden' && <HiddenRuns {...entry} />}
                    {entry.kind === 'used' && (
                        <ToolBlock
                            nanoId={nano.id}
                            use={entry}
                            services={services}
                            asked={entry.output ? undefined : questions.get(entry.id)}
                            held={held.has(entry)}
                            working={working}
                            startingComputer={chat.starting_computer}
                        />
                    )}
                </Fragment>
            ))}
            {wantsTakeover(approvals) && (
                <TakeoverCard nano={nano} messageId={chat.approvals_in} asked={approvals} />
            )}
            {approvals.length > 0 && !wantsTakeover(approvals) && (
                <ApprovalCard
                    nano={nano}
                    messageId={chat.approvals_in}
                    asked={approvals}
                    held={held.size}
                    offer={chat.approval_offer}
                    services={services}
                />
            )}
            {signInsNeeded(entries, services).map((service) => (
                <SignInCard key={service.id} service={service} />
            ))}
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
