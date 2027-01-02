import { Fragment } from 'react';
import type { RefObject } from 'react';

import Announced from '@/components/chat/Announced';
import CardLink from '@/components/chat/CardLink';
import ChatError from '@/components/chat/ChatError';
import ChatRemark from '@/components/chat/ChatRemark';
import ChatLine from '@/components/chat/ChatLine';
import ChatStart from '@/components/chat/ChatStart';
import DayHeading from '@/components/chat/DayHeading';
import SignInCard from '@/components/chat/SignInCard';
import Speaker from '@/components/chat/Speaker';
import { JustSent } from '@/components/chat/Bubble';
import type { Actions } from '@/components/chat/Bubble';
import Timeline from '@/components/chat/Timeline';
import SubagentLine from '@/components/chat/SubagentLine';
import WaitingNote from '@/components/chat/WaitingNote';
import { ForPeopleNote } from '@/components/groups/ForPeople';
import GroupFace from '@/components/groups/GroupFace';
import SentTo from '@/components/groups/SentTo';
import { passedCard } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import { landing, newestOwn, ownCards } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { LoadEarlier, useArrival, useReach } from '@/lib/earlier';
import type { Outgoing } from '@/lib/drafts';
import { useGroupDrafts } from '@/lib/feed';
import { cardsOf, currentLines, nanosOf, newestAnswer, sentTo, thinking } from '@/lib/groups';
import { useGradually } from '@/lib/gradually';
import { useListening } from '@/lib/listening';
import { isDrawn, messageId } from '@/lib/jump';
import { useLines } from '@/lib/lines';
import { answered } from '@/lib/replies';
import type { Answered } from '@/lib/replies';
import { placesOf } from '@/lib/subagents';
import { signInsNeeded } from '@/lib/tools';
import type { Group, GroupChat, Service } from '@/lib/types';
import { firstOfWriter } from '@/lib/writers';

interface Props {
    group: Group;
    chat: GroupChat;
    services: Service[];
    scroller: RefObject<HTMLDivElement | null>;
    /** What was just sent, until the chat has it. */
    outgoing?: Outgoing;
    onReply: (answers: Answered) => void;
}

const SPEAKER = 'relative flex max-w-full items-center gap-2 text-body font-medium';

export default function GroupConversation(props: Props) {
    const { group, chat, services, scroller, outgoing, onReply } = props;
    const { members, teamwork, subagents } = chat;
    const place = useListening(`/groups/${group.id}`);
    const reach = useReach(chat, currentLines(chat, useGroupDrafts(group.id)));
    const { entries, runs, pulls, exchanges, gapsBefore } = reach;
    const cards = cardsOf(members);
    const own = ownCards(cards);
    const { lines: all, keep, toggle } = useLines(entries, { cards, runs, pulls, gapsBefore });
    const arriving = landing(outgoing, newestOwn(chat.lines));
    const lines = all.filter(({ key }) => key !== arriving);
    const { shown, drawAll } = useGradually(lines, scroller);
    const jump = (key: string, smoothly?: boolean) => {
        if (!isDrawn(messageId(key))) {
            drawAll();
        }

        reach.jump(key, smoothly);
    };
    const speakers = nanosOf(lines, entries, members);
    const sent = new Map(entries.map((entry) => [entry.key, entry]));
    const places = placesOf(entries, subagents);
    const headings = dayHeadings([...entries.filter(({ key }) => key !== arriving), outgoing]);
    const first = firstOfWriter(lines, [], headings);
    const passed = passedCard(lines);

    useArrival(jump);

    if (
        entries.length === 0 &&
        !outgoing &&
        !members.some(({ working, error, note }) => working || error || note)
    ) {
        return (
            <ChatStart face={<GroupFace members={members} className="size-12" />}>
                Everyone here reads what you write. Type @ to ask only some of them.
            </ChatStart>
        );
    }

    const reply: Actions['onReply'] = (message, part, { id, name }) =>
        onReply({
            ...answered(message, part),
            ...(name && { writer: name, nano: id || undefined }),
        });

    function show(line: Line, before: Line | undefined) {
        const id = speakers.get(line.key);
        const member = members.find((one) => one.id === id);
        // A nano that left still has its name on what it said...
        const entry = sent.get(line.kind === 'used' ? line.use.key : line.key);
        const name = member?.name ?? entry?.author;
        const isNew = !before || speakers.get(before.key) !== id;
        // What a nano wrote on its way to an answer isn't the group's...
        const isGroups = line.key.startsWith('message-');
        const quotes = entry?.kind === 'said' ? entry.replies : [];

        return (
            <>
                {line.kind === 'said' && <DayHeading text={headings.get(line.key)} />}
                {name && isNew && (
                    <p data-from="speaker" className={SPEAKER}>
                        <Speaker beside face={member} name={name} />
                    </p>
                )}
                <ChatLine
                    line={line}
                    first={first.has(line.key)}
                    place={member && isGroups ? place : undefined}
                    onReply={isGroups ? reply : undefined}
                    onJump={quotes.length > 0 ? (key) => jump(key) : undefined}
                    nano={{ id: id ?? 0, name: name ?? '' }}
                    group={group.name}
                    exchanges={exchanges}
                    started={line.kind === 'used' ? places.at.get(line.use.key) : undefined}
                    services={services}
                    startingComputer={member?.starting_computer ?? false}
                    onOpen={keep}
                    onToggle={toggle}
                />
                {entry?.for_people && <ForPeopleNote />}
                {!name && entry && (
                    <SentTo faces={sentTo(entry, members)} className="max-w-full self-end" />
                )}
            </>
        );
    }

    return (
        <>
            <Announced newest={newestAnswer(chat.lines)} isDone />
            {reach.around && <LoadEarlier around={reach.around} />}
            <Timeline
                scroller={scroller}
                loading={reach.loading}
                starting={outgoing !== undefined}
                faces
                notice={passed && <CardLink card={passed} count={own.length} scroller={scroller} />}
            >
                {shown.map((line, index) => (
                    <Fragment key={line.key}>{show(line, shown[index - 1])}</Fragment>
                ))}
                {outgoing && <JustSent outgoing={outgoing} day={headings.get(outgoing.key)} />}
                {outgoing?.forPeople && <ForPeopleNote />}
                {thinking(members, entries).map((member) => (
                    <p key={member.id} data-from="speaker" data-enter className={SPEAKER}>
                        <Speaker beside face={member} name={`${member.name} is working`} busy />
                    </p>
                ))}
                {places.loose.map((subagent) => (
                    <Fragment key={subagent.id}>
                        {members
                            .filter(({ id }) => id === subagent.nano_id)
                            .map((member) => (
                                <p key={member.id} data-from="speaker" className={SPEAKER}>
                                    <Speaker beside face={member} name={member.name} />
                                </p>
                            ))}
                        <SubagentLine subagent={subagent} />
                    </Fragment>
                ))}
                {signInsNeeded(entries, services).map((service) => (
                    <SignInCard key={service.id} service={service} />
                ))}
                <WaitingNote teamwork={teamwork} />
                {chat.quiet && (
                    <p role="status" className="chat-note">
                        Nobody had anything to add.
                    </p>
                )}
                {members.map(
                    ({ id, name, error }) =>
                        error && <ChatError key={id}>{`${name}: ${error}`}</ChatError>,
                )}
                {members.map(
                    ({ id, name, note }) =>
                        note && <ChatRemark key={id}>{`${name}: ${note}`}</ChatRemark>,
                )}
            </Timeline>
        </>
    );
}
