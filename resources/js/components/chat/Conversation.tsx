import { Fragment } from 'react';
import type { RefObject } from 'react';

import { UserBubble } from '@/components/chat/Bubble';
import CardLink from '@/components/chat/CardLink';
import ChatError from '@/components/chat/ChatError';
import ChatRemark from '@/components/chat/ChatRemark';
import ChatLine from '@/components/chat/ChatLine';
import ChatStart from '@/components/chat/ChatStart';
import DayHeading from '@/components/chat/DayHeading';
import SubagentLine from '@/components/chat/SubagentLine';
import SignInCard from '@/components/chat/SignInCard';
import Timeline from '@/components/chat/Timeline';
import WaitingNote from '@/components/chat/WaitingNote';
import Glyph from '@/components/Glyph';
import { passedCard } from '@/lib/activity';
import { ownCards, shownEntries } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { LoadEarlier, useReach } from '@/lib/earlier';
import { useDraft } from '@/lib/feed';
import { useLines } from '@/lib/lines';
import { placesOf } from '@/lib/subagents';
import { answered } from '@/lib/replies';
import type { Answered } from '@/lib/replies';
import { signInsNeeded } from '@/lib/tools';
import type { Chat, Nano, Service } from '@/lib/types';
import { firstOfWriter } from '@/lib/writers';

interface Props {
    nano: Nano;
    chat: Chat;
    services: Service[];
    scroller: RefObject<HTMLDivElement | null>;
    /** Left out while the nano can't be written to. */
    onReply?: (answers: Answered) => void;
}

export default function Conversation({ nano, chat, services, scroller, onReply }: Props) {
    const { cards, queued, teamwork, subagents, working, error, note } = chat;
    const reach = useReach(chat, shownEntries(chat, useDraft(nano.id)));
    const { entries, runs, gapsBefore, jump } = reach;
    const { lines, keep, toggle } = useLines(entries, { cards, runs, gapsBefore });
    const places = placesOf(entries, subagents);
    const headings = dayHeadings(entries);
    const first = firstOfWriter(lines, queued, headings);
    const own = ownCards(cards);
    const passed = queued.length > 0 ? own[0] : passedCard(lines);
    const actions = {
        nano,
        onJump: jump,
        onReply:
            onReply && ((message: Parameters<typeof answered>[0]) => onReply(answered(message))),
    };

    if (entries.length === 0 && queued.length === 0 && !error) {
        return (
            <ChatStart face={<Glyph seed={nano.glyph} color={nano.color} className="size-12" />}>
                Say hello, or give {nano.name} something to do.
            </ChatStart>
        );
    }

    return (
        <>
            {reach.around && <LoadEarlier around={reach.around} />}
            <Timeline
                scroller={scroller}
                loading={reach.loading}
                notice={passed && <CardLink card={passed} count={own.length} scroller={scroller} />}
            >
                {lines.map((line) => (
                    <Fragment key={line.key}>
                        {line.kind === 'said' && <DayHeading text={headings.get(line.key)} />}
                        <ChatLine
                            {...actions}
                            line={line}
                            first={first.has(line.key)}
                            exchanges={teamwork.exchanges}
                            subagents={places}
                            services={services}
                            startingComputer={chat.starting_computer}
                            onOpen={keep}
                            onToggle={toggle}
                        />
                    </Fragment>
                ))}
                {places.loose.map((subagent) => (
                    <SubagentLine key={subagent.id} subagent={subagent} />
                ))}
                {signInsNeeded(entries, services).map((service) => (
                    <SignInCard key={service.id} service={service} />
                ))}
                {!working && <WaitingNote teamwork={teamwork} />}
                {queued.map(({ key, writer, text, files, reply_to: quote }) => (
                    <UserBubble
                        {...actions}
                        key={key}
                        name={key}
                        writer={writer}
                        first={first.has(key)}
                        text={text}
                        files={files}
                        quote={quote}
                        queued
                    />
                ))}
                {error && <ChatError>{error}</ChatError>}
                {note && <ChatRemark>{note}</ChatRemark>}
            </Timeline>
        </>
    );
}
