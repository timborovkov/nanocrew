import { Head, usePage } from '@inertiajs/react';
import { useRef, useState } from 'react';
import type { RefObject } from 'react';

import BesideChat from '@/components/chat/BesideChat';
import type { Beside } from '@/components/chat/BesideChat';
import Composer from '@/components/chat/Composer';
import MessageQueue from '@/components/chat/MessageQueue';
import { ForPeopleButton, ForPeopleLine } from '@/components/groups/ForPeople';
import GroupConversation from '@/components/groups/GroupConversation';
import GroupHeader from '@/components/groups/GroupHeader';
import GroupSettings from '@/components/groups/GroupSettings';
import SentTo from '@/components/groups/SentTo';
import SidePanel from '@/components/SidePanel';
import { newestOwn } from '@/lib/chat';
import { goesTo, isBusy, namedIn } from '@/lib/groups';
import { answerWith, useMessage, useOpenChat } from '@/lib/message';
import type { Answered } from '@/lib/replies';
import { useWatching } from '@/lib/watching';
import { useBeside } from '@/lib/use-beside';
import type { Group, GroupChat, Service, SharedProps } from '@/lib/types';

interface Props extends Beside {
    group: Group;
    groupChat: GroupChat;
    services: Service[];
}

export default function Show(props: Props) {
    const { group, groupChat: chat, services, subagent, openedFile, pull } = props;
    const [settingsOpen, setSettingsOpen] = useState(false);
    useWatching(`/groups/${group.id}`);
    const closeBeside = useBeside(Boolean(subagent ?? openedFile ?? pull));
    const nano = chat.members.find(({ id }) => id === subagent?.nano_id);
    const showsSettings = settingsOpen && !subagent && !openedFile && !pull;

    function toggleSettings() {
        closeBeside();
        setSettingsOpen(!showsSettings);
    }

    return (
        <div className="flex h-full">
            <Head title={group.name} />
            <Chat
                key={group.id}
                group={group}
                chat={chat}
                services={services}
                settingsOpen={showsSettings}
                onToggleSettings={toggleSettings}
            />
            <BesideChat
                subagent={subagent}
                openedFile={openedFile}
                pull={pull}
                nano={nano}
                pullNano={chat.members.find(({ id }) => id === pull?.nano_id)}
                group={group.id}
                services={services}
                onClose={closeBeside}
            />
            {showsSettings && (
                <SidePanel label="Group settings" onClose={() => setSettingsOpen(false)}>
                    <GroupSettings key={group.id} group={group} chat={chat} />
                </SidePanel>
            )}
        </div>
    );
}

interface ChatProps {
    group: Group;
    chat: GroupChat;
    services: Service[];
    settingsOpen: boolean;
    onToggleSettings: () => void;
}

function Chat({ group, chat, services, settingsOpen, onToggleSettings }: ChatProps) {
    const scroller = useRef<HTMLDivElement>(null);
    const address = `/groups/${group.id}`;
    const box = useRef<HTMLTextAreaElement>(null);
    const outgoing = useOpenChat(address);

    function reply(answer: Answered) {
        answerWith(address, answer);
        box.current?.focus();
    }

    return (
        <section
            aria-label={`Group ${group.name}`}
            className="relative flex h-full min-w-0 flex-1 flex-col"
        >
            <GroupHeader
                group={group}
                chat={chat}
                settingsOpen={settingsOpen}
                onToggleSettings={onToggleSettings}
            />
            <GroupConversation
                group={group}
                chat={chat}
                services={services}
                scroller={scroller}
                outgoing={outgoing}
                onReply={reply}
            />
            <MessageQueue
                chat={address}
                who="everyone"
                queue={chat.queue}
                onLeave={() => box.current?.focus()}
            />
            <MessageBox group={group} chat={chat} scroller={scroller} box={box} />
        </section>
    );
}

interface MessageBoxProps extends Pick<ChatProps, 'group' | 'chat'> {
    scroller: RefObject<HTMLDivElement | null>;
    box: RefObject<HTMLTextAreaElement | null>;
}

/** On its own, because it's drawn again with every key and the chat is long. */
function MessageBox({ group, chat, scroller, box }: MessageBoxProps) {
    const { crew, isShared } = usePage<SharedProps & { isShared: boolean }>().props;
    const address = `/groups/${group.id}`;
    const message = useMessage(address, newestOwn(chat.lines), () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );
    const { forPeople } = message;
    const recipients = forPeople
        ? []
        : goesTo(message.whole, message.picked, chat, message.replies);
    const named = forPeople ? namedIn(message.whole, message.picked, chat.members) : undefined;
    const asking = chat.members.find(({ id }) => id === chat.asking);

    return (
        <Composer
            name={group.name}
            chat={address}
            placeholder={forPeople ? 'Message the people here' : asking && `Answer ${asking.name}`}
            working={isBusy(chat)}
            // Nobody works on it, so there's nothing to wait for...
            canQueue={chat.queue.is_busy && !forPeople}
            tools={
                (isShared || forPeople) && (
                    <ForPeopleButton
                        isOn={forPeople}
                        onToggle={() => message.onlyForPeople(!forPeople)}
                    />
                )
            }
            lead={forPeople && <ForPeopleLine named={named} />}
            nanos={crew.filter(({ id }) => chat.members.some((member) => member.id === id))}
            note={
                recipients.length > 0 && (
                    <div className="mb-2 ml-auto w-fit max-w-full rounded-full border bg-dialog px-3 py-1.5">
                        <SentTo faces={recipients} />
                    </div>
                )
            }
            message={
                named ? { ...message, canSend: false, send: () => box.current?.focus() } : message
            }
            box={box}
        />
    );
}
