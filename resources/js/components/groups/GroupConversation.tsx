import { Fragment } from 'react';
import type { RefObject } from 'react';

import CardLink from '@/components/chat/CardLink';
import ChatError from '@/components/chat/ChatError';
import ChatRemark from '@/components/chat/ChatRemark';
import ChatLine from '@/components/chat/ChatLine';
import ChatStart from '@/components/chat/ChatStart';
import DayHeading from '@/components/chat/DayHeading';
import SignInCard from '@/components/chat/SignInCard';
import Speaker from '@/components/chat/Speaker';
import Timeline from '@/components/chat/Timeline';
import SubagentLine from '@/components/chat/SubagentLine';
import WaitingNote from '@/components/chat/WaitingNote';
import GroupFace from '@/components/groups/GroupFace';
import SentTo from '@/components/groups/SentTo';
import { passedCard } from '@/lib/activity';
import type { Line } from '@/lib/activity';
import { ownCards } from '@/lib/chat';
import { dayHeadings } from '@/lib/days';
import { useGroupDrafts } from '@/lib/feed';
import { cardsOf, currentLines, nanosOf, sentTo, thinking } from '@/lib/groups';
import { useLines } from '@/lib/lines';
import { placesOf } from '@/lib/subagents';
import { signInsNeeded } from '@/lib/tools';
import type { Group, GroupChat, Service } from '@/lib/types';
import { firstOfWriter } from '@/lib/writers';

interface Props {
    group: Group;
    chat: GroupChat;
    services: Service[];
    scroller: RefObject<HTMLDivElement | null>;
}

const SPEAKER = 'flex max-w-full items-center gap-1.5 text-label text-muted-foreground';

export default function GroupConversation({ group, chat, services, scroller }: Props) {
    const { members, teamwork, subagents, runs } = chat;
    const entries = currentLines(chat, useGroupDrafts(group.id));
    const cards = cardsOf(members);
    const own = ownCards(cards);
    const { lines, keep, toggle } = useLines(entries, { cards, runs });
    const speakers = nanosOf(lines, entries, members);
    const sent = new Map(entries.map((entry) => [entry.key, entry]));
    const places = placesOf(entries, subagents);
    const headings = dayHeadings(entries);
    const first = firstOfWriter(lines, [], headings);
    const passed = passedCard(lines);

    if (
        entries.length === 0 &&
        !members.some(({ working, error, note }) => working || error || note)
    ) {
        return (
            <ChatStart face={<GroupFace members={members} className="size-12" />}>
                Everyone here reads what you write. Type @ to ask only some of them.
            </ChatStart>
        );
    }

    function show(line: Line, before: Line | undefined) {
        const id = speakers.get(line.key);
        const member = members.find((one) => one.id === id);
        // A nano that left still has its name on what it said...
        const entry = sent.get(line.kind === 'used' ? line.use.key : line.key);
        const name = member?.name ?? entry?.author;
        const isNew = !before || speakers.get(before.key) !== id;

        return (
            <>
                {line.kind === 'said' && <DayHeading text={headings.get(line.key)} />}
                {name && isNew && (
                    <p data-from="speaker" className={SPEAKER}>
                        <Speaker face={member} name={name} />
                    </p>
                )}
                <ChatLine
                    line={line}
                    first={first.has(line.key)}
                    nano={{ id: id ?? 0, name: name ?? '' }}
                    group={group.name}
                    exchanges={teamwork.exchanges}
                    subagents={places}
                    services={services}
                    startingComputer={member?.starting_computer ?? false}
                    onOpen={keep}
                    onToggle={toggle}
                />
                {!name && entry && (
                    <SentTo faces={sentTo(entry, members)} className="max-w-full self-end" />
                )}
            </>
        );
    }

    return (
        <Timeline
            scroller={scroller}
            notice={passed && <CardLink card={passed} count={own.length} scroller={scroller} />}
        >
            {lines.map((line, index) => (
                <Fragment key={line.key}>{show(line, lines[index - 1])}</Fragment>
            ))}
            {thinking(members, entries).map((member) => (
                <p key={member.id} data-from="speaker" className={SPEAKER}>
                    <Speaker face={member} name={`${member.name} is working`} busy />
                </p>
            ))}
            {places.loose.map((subagent) => (
                <Fragment key={subagent.id}>
                    {members
                        .filter(({ id }) => id === subagent.nano_id)
                        .map((member) => (
                            <p key={member.id} data-from="speaker" className={SPEAKER}>
                                <Speaker face={member} name={member.name} />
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
    );
}
