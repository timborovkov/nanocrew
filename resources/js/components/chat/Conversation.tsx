import { Fragment } from 'react';
import type { ReactNode, RefObject } from 'react';

import Announced from '@/components/chat/Announced';
import { JustSent, UserBubble } from '@/components/chat/Bubble';
import CodingCards from '@/components/chat/CodingCards';
import CardLink from '@/components/chat/CardLink';
import ChatError from '@/components/chat/ChatError';
import ChatRemark from '@/components/chat/ChatRemark';
import ChatLine from '@/components/chat/ChatLine';
import AboutSideChat from '@/components/chat/AboutSideChat';
import ChatStart from '@/components/chat/ChatStart';
import DayHeading from '@/components/chat/DayHeading';
import SubagentLine from '@/components/chat/SubagentLine';
import SignInCard from '@/components/chat/SignInCard';
import Timeline from '@/components/chat/Timeline';
import WaitingNote from '@/components/chat/WaitingNote';
import Face from '@/components/Face';
import { passedCard } from '@/lib/activity';
import {
    isThinking,
    landing,
    newestOwn,
    ownCards,
    continuesTurn,
    shownEntries,
    SOURCES,
    startsOfTurns,
} from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { LoadEarlier, useArrival, useReach } from '@/lib/earlier';
import type { Outgoing } from '@/lib/drafts';
import { useDraft } from '@/lib/feed';
import { useGradually } from '@/lib/gradually';
import { newestAnswer, useReadingAloud } from '@/lib/listening';
import { isDrawn, messageId } from '@/lib/jump';
import { useLines } from '@/lib/lines';
import { codingPlaces } from '@/lib/coding-sessions';
import { placesOf } from '@/lib/subagents';
import { answered } from '@/lib/replies';
import type { Answered } from '@/lib/replies';
import { signInsNeeded } from '@/lib/tools';
import { chatPath } from '@/lib/side-chats';
import type { Chat, Nano, OpenedSideChat, Service } from '@/lib/types';
import { firstOfWriter } from '@/lib/writers';

interface Props {
    nano: Nano;
    chat: Chat;
    services: Service[];
    scroller: RefObject<HTMLDivElement | null>;
    /** What was just sent, until the chat has it. */
    outgoing?: Outgoing;
    /** Left out while the nano can't be written to. */
    onReply?: (answers: Answered) => void;
    /** What to show before anything was said, to get someone going. */
    ideas?: ReactNode;
    /** The other chat it is, or none for the nano's main one. */
    sideChat?: OpenedSideChat | null;
}

export default function Conversation(props: Props) {
    const { nano, chat, services, scroller, outgoing, onReply, ideas, sideChat } = props;
    const place = useReadingAloud(chatPath(nano, sideChat), nano, chat);
    const arriving = landing(outgoing, newestOwn(chat.entries, chat.queued));
    const queued = chat.queued.filter(({ key }) => key !== arriving);
    const { cards, teamwork, subagents, working, error, note } = chat;
    const reach = useReach(chat, shownEntries(chat, useDraft(nano.id, sideChat)));
    const { entries, runs, pulls, exchanges, gapsBefore } = reach;
    const { lines: all, keep, toggle } = useLines(entries, { cards, runs, pulls, gapsBefore });
    const lines = all.filter(({ key }) => key !== arriving);
    const places = placesOf(entries, subagents);
    const coding = codingPlaces(entries, chat.coding);
    const headings = dayHeadings([...entries.filter(({ key }) => key !== arriving), outgoing]);
    const first = firstOfWriter(lines, queued, headings);
    const { shown, drawAll } = useGradually(lines, scroller);
    const turns = startsOfTurns(lines);
    const lastTurn = [...turns].at(-1);
    const own = ownCards(cards);
    const passed = queued.length > 0 ? own[0] : passedCard(lines);
    const jump = (key: string, smoothly?: boolean) => {
        if (!isDrawn(messageId(key))) {
            drawAll();
        }

        reach.jump(key, smoothly);
    };
    const actions = {
        nano,
        place,
        onJump: (key: string) => jump(key),
        onReply:
            onReply &&
            ((...[message, part]: Parameters<typeof answered>) => onReply(answered(message, part))),
    };

    useArrival(jump);

    if (entries.length === 0 && chat.queued.length === 0 && !outgoing && !error) {
        return (
            <ChatStart face={<Face nano={nano} className="size-20" />} ideas={ideas}>
                {beginning(nano)}
                <AboutSideChat nano={nano} sideChat={sideChat} />
            </ChatStart>
        );
    }

    return (
        <>
            {/* What's read aloud needs nobody to say it too... */}
            {!nano.reads_aloud && <Announced newest={answerOf(chat, nano)} isDone={!working} />}
            {reach.around && <LoadEarlier around={reach.around} />}
            <Timeline
                scroller={scroller}
                loading={reach.loading}
                starting={outgoing !== undefined}
                faces
                notice={passed && <CardLink card={passed} count={own.length} scroller={scroller} />}
            >
                {shown.map((line) => (
                    <Fragment key={line.key}>
                        {line.kind === 'said' && <DayHeading text={headings.get(line.key)} />}
                        {turns.has(line.key) && (
                            <span data-from="face">
                                <Face
                                    nano={nano}
                                    className="size-10"
                                    busy={working && line.key === lastTurn}
                                />
                            </span>
                        )}
                        <ChatLine
                            {...actions}
                            line={line}
                            first={first.has(line.key)}
                            exchanges={exchanges}
                            started={line.kind === 'used' ? places.at.get(line.use.key) : undefined}
                            coding={line.kind === 'used' ? coding.at.get(line.use.key) : undefined}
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
                <CodingCards sessions={coding.loose} />
                {signInsNeeded(entries, services).map((service) => (
                    <SignInCard key={service.id} service={service} />
                ))}
                {!working && <WaitingNote teamwork={teamwork} />}
                {queued.map(({ key, writer, text, trigger, picked, files, replies }) => (
                    <UserBubble
                        {...actions}
                        key={key}
                        name={key}
                        writer={writer}
                        first={first.has(key)}
                        text={text}
                        source={SOURCES[trigger]}
                        picked={picked}
                        files={files}
                        quotes={replies}
                        queued
                    />
                ))}
                {outgoing ? (
                    <JustSent
                        outgoing={outgoing}
                        nano={nano.name}
                        day={headings.get(outgoing.key)}
                    />
                ) : (
                    // It goes on below what it already said, or begins anew...
                    <Thinking
                        nano={nano}
                        shown={isThinking(working, lines)}
                        continues={queued.length === 0 && continuesTurn(lines)}
                    />
                )}
                {error && <ChatError>{error}</ChatError>}
                {note && <ChatRemark>{note}</ChatRemark>}
            </Timeline>
        </>
    );
}

function answerOf({ entries }: Chat, { name }: Nano) {
    const key = newestAnswer(entries);
    const entry = entries.findLast((one) => one.key === key);

    return entry?.kind === 'said' ? { key: entry.key, name, text: entry.text } : undefined;
}

interface ThinkingProps {
    nano: Nano;
    shown: boolean;
    /** Whether it's below something it already said. */
    continues: boolean;
}

/** Its face where the next message will be, so the wait has someone in it. */
function Thinking({ nano, shown, continues }: ThinkingProps) {
    return (
        shown && (
            <p role="status" data-from="thinking" data-continues={continues || undefined}>
                {!continues && <Face nano={nano} className="size-8 sm:size-10" busy lively />}
                <span className="shimmer text-body-sm">
                    <span className="sr-only">{nano.name} is </span>
                    {continues ? 'Still at it' : 'Thinking'}
                </span>
            </p>
        )
    );
}

/** What a chat without messages says. */
function beginning({ name, archived_at }: Nano): string {
    return archived_at
        ? 'There are no messages here.'
        : `Say hello, or give ${name} something to do.`;
}
