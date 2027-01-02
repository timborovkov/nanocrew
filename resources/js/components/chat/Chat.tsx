import { usePage } from '@inertiajs/react';
import { useRef } from 'react';
import type { RefObject } from 'react';

import ArchivedNotice from '@/components/chat/ArchivedNotice';
import CallCard from '@/components/chat/CallCard';
import ChatHeader from '@/components/chat/ChatHeader';
import CommandCard from '@/components/chat/CommandCard';
import Composer from '@/components/chat/Composer';
import Conversation from '@/components/chat/Conversation';
import DropZone from '@/components/chat/DropZone';
import GoalCard from '@/components/chat/GoalCard';
import { KeepAtItButton } from '@/components/chat/KeepAtIt';
import MeetingCard from '@/components/chat/MeetingCard';
import Suggestions from '@/components/chat/Suggestions';
import MessageQueue from '@/components/chat/MessageQueue';
import VoiceChatBar, { useTalking } from '@/components/chat/VoiceChatBar';
import ModelHint from '@/components/models/ModelHint';
import { newestOwn, ownCards } from '@/lib/chat';
import { addTo, answerWith, useMessage, useOpenChat } from '@/lib/message';
import type { Command } from '@/lib/commands';
import { isCodingOrWaits } from '@/lib/coding-sessions';
import { hasOwnAtWork } from '@/lib/subagents';
import type { Answered } from '@/lib/replies';
import { useVoiceChat } from '@/lib/voice-chat';
import { chatPath } from '@/lib/side-chats';
import type { Chat as ChatData, Nano, OpenedSideChat, Service, SharedProps } from '@/lib/types';
import { PANELS } from '@/panels';

interface Props {
    nano: Nano;
    chat: ChatData;
    /** The other chat it is, or null for the nano's main one. */
    sideChat: OpenedSideChat | null;
    services: Service[];
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

export default function Chat(props: Props) {
    const { nano, chat, sideChat, services, openPanel, onOpenPanel } = props;
    const scroller = useRef<HTMLDivElement>(null);
    const box = useRef<HTMLTextAreaElement>(null);
    const address = chatPath(nano, sideChat);
    const outgoing = useOpenChat(address);

    function reply(answer: Answered) {
        answerWith(address, answer);
        box.current?.focus();
    }

    return (
        <DropZone
            label={`Chat with ${nano.name}`}
            hint="Drop files to add them"
            closed={nano.archived_at !== null}
            onFiles={(files) => addTo(address, files)}
        >
            <ChatHeader
                nano={nano}
                chat={chat}
                sideChat={sideChat}
                openPanel={openPanel}
                onOpenPanel={onOpenPanel}
            />
            <Conversation
                nano={nano}
                chat={chat}
                sideChat={sideChat}
                services={services}
                scroller={scroller}
                outgoing={outgoing}
                onReply={nano.archived_at ? undefined : reply}
                ideas={
                    !nano.archived_at && <Suggestions role={nano.role} chat={address} box={box} />
                }
            />
            {nano.archived_at ? (
                <ArchivedNotice nano={nano} />
            ) : (
                <>
                    <ModelHint nano={nano} />
                    {chat.meetings.map((meeting) => (
                        <MeetingCard key={meeting.id} meeting={meeting} />
                    ))}
                    {chat.calls.map((call) => (
                        <CallCard key={call.id} call={call} name={nano.name} />
                    ))}
                    {chat.commands.map((command) => (
                        <CommandCard key={command.key} command={command} chat={address} />
                    ))}
                    {chat.goal && <GoalCard key={chat.goal.id} goal={chat.goal} />}
                    <MessageQueue
                        chat={address}
                        who={nano.name}
                        queue={chat.queue}
                        onLeave={() => box.current?.focus()}
                    />
                    <MessageBox
                        nano={nano}
                        chat={chat}
                        sideChat={sideChat}
                        scroller={scroller}
                        box={box}
                        onOpenPanel={onOpenPanel}
                    />
                </>
            )}
        </DropZone>
    );
}

interface MessageBoxProps extends Pick<Props, 'nano' | 'chat' | 'sideChat' | 'onOpenPanel'> {
    scroller: RefObject<HTMLDivElement | null>;
    box: RefObject<HTMLTextAreaElement | null>;
}

/** Where they write or talk. On its own, because it's drawn again with every key and the chat is long. */
function MessageBox({ nano, chat, sideChat, scroller, box, onOpenPanel }: MessageBoxProps) {
    const { crew } = usePage<SharedProps>().props;
    const address = chatPath(nano, sideChat);
    const message = useMessage(address, newestOwn(chat.entries, chat.queued), () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );
    const talk = useVoiceChat(address);
    const talking = useTalking(address, nano.name);
    // Only the main chat has these two so far...
    const isMain = sideChat === null;
    const startTalking = isMain ? talking : undefined;
    const canKeepAt = isMain && (!chat.goal || message.keepsAt);

    function toggleKeepAt() {
        message.keepAt(!message.keepsAt);
        box.current?.focus();
    }

    const commands: Command[] = [
        isMain && {
            name: 'keep-at-it',
            description: message.keepsAt
                ? 'Don’t keep at the next message after all'
                : 'Go on with your next message until it’s done',
            run: toggleKeepAt,
            unavailable: canKeepAt
                ? undefined
                : `${nano.name} already keeps at something for you. End that first, above the message box.`,
        },
        isMain && {
            name: 'voice',
            description: 'Talk instead of typing',
            run: () => startTalking?.(),
            unavailable: startTalking
                ? undefined
                : 'You can’t start a voice chat now. Finish speaking your message first, or turn on listening and reading aloud in Settings, under Voice.',
        },
        ...PANELS.map(({ id, about }) => ({
            name: id,
            description: about,
            run: () => onOpenPanel(id),
        })),
        {
            name: 'model',
            description: 'Choose its model, in its profile',
            run: () => onOpenPanel('profile'),
        },
    ].filter((command) => command !== false);

    if (talk) {
        return (
            <VoiceChatBar talk={talk} chat={chat} needsAnswer={ownCards(chat.cards).length > 0} />
        );
    }

    return (
        <Composer
            name={nano.name}
            chat={address}
            working={
                chat.working ||
                chat.teamwork.is_own ||
                hasOwnAtWork(chat.subagents) ||
                chat.coding.some(isCodingOrWaits)
            }
            // It has all the time it needs, so there's nothing to wait for...
            canQueue={chat.queue.is_busy && !message.keepsAt}
            tools={canKeepAt && <KeepAtItButton isOn={message.keepsAt} onToggle={toggleKeepAt} />}
            commands={commands}
            others={crew.filter(({ id }) => id !== nano.id)}
            onTalk={startTalking}
            message={message}
            box={box}
        />
    );
}
