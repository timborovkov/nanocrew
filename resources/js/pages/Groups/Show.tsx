import { Head, usePage } from '@inertiajs/react';
import { useRef, useState } from 'react';

import Composer from '@/components/chat/Composer';
import MessageQueue from '@/components/chat/MessageQueue';
import GroupConversation from '@/components/groups/GroupConversation';
import GroupHeader from '@/components/groups/GroupHeader';
import GroupSettings from '@/components/groups/GroupSettings';
import SentTo from '@/components/groups/SentTo';
import SubagentPanel from '@/components/chat/SubagentPanel';
import SidePanel from '@/components/SidePanel';
import { newestOwn } from '@/lib/chat';
import { goesTo, isBusy } from '@/lib/groups';
import { answerWith, useMessage } from '@/lib/message';
import type { Answered } from '@/lib/replies';
import { useWatching } from '@/lib/watching';
import { useSubagent } from '@/lib/subagent-panel';
import type { Group, GroupChat, OpenedSubagent, Service, SharedProps } from '@/lib/types';

interface Props {
    group: Group;
    groupChat: GroupChat;
    services: Service[];
    /** The one that's open beside the chat. */
    subagent: OpenedSubagent | null;
}

export default function Show({ group, groupChat: chat, services, subagent }: Props) {
    const [settingsOpen, setSettingsOpen] = useState(false);
    useWatching(`/groups/${group.id}`);
    const closeSubagent = useSubagent(subagent);
    const nano = chat.members.find(({ id }) => id === subagent?.nano_id);
    const showsSettings = settingsOpen && !subagent;

    function toggleSettings() {
        closeSubagent();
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
            {subagent && nano && (
                <SubagentPanel
                    key={subagent.id}
                    subagent={subagent}
                    nano={nano}
                    services={services}
                    onClose={closeSubagent}
                />
            )}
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
    const { crew } = usePage<SharedProps>().props;
    const scroller = useRef<HTMLDivElement>(null);
    const address = `/groups/${group.id}`;
    const box = useRef<HTMLTextAreaElement>(null);
    const message = useMessage(address, newestOwn(chat.lines), () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );
    const recipients = goesTo(message.whole, message.picked, chat, message.replies);
    function reply(answer: Answered) {
        answerWith(address, answer);
        box.current?.focus();
    }

    const asking = chat.members.find(({ id }) => id === chat.asking);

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
                outgoing={message.outgoing}
                onReply={reply}
            />
            <MessageQueue
                chat={address}
                who="everyone"
                queue={chat.queue}
                onLeave={() => box.current?.focus()}
            />
            <Composer
                name={group.name}
                chat={address}
                placeholder={asking && `Answer ${asking.name}`}
                working={isBusy(chat)}
                canQueue={chat.queue.is_busy}
                nanos={crew.filter(({ id }) => chat.members.some((member) => member.id === id))}
                note={
                    recipients.length > 0 && (
                        <div className="mb-2 ml-auto w-fit max-w-full rounded-full border bg-dialog px-3 py-1.5">
                            <SentTo faces={recipients} />
                        </div>
                    )
                }
                message={message}
                box={box}
            />
        </section>
    );
}
