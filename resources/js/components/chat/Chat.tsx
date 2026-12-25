import { usePage } from '@inertiajs/react';
import { useRef } from 'react';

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
import { answerWith, useMessage } from '@/lib/message';
import type { Command } from '@/lib/commands';
import { hasOwnAtWork } from '@/lib/subagents';
import type { Answered } from '@/lib/replies';
import { useVoiceChat } from '@/lib/voice-chat';
import type { Chat as ChatData, Nano, Service, SharedProps } from '@/lib/types';
import { PANELS } from '@/panels';

interface Props {
    nano: Nano;
    chat: ChatData;
    services: Service[];
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

export default function Chat({ nano, chat, services, openPanel, onOpenPanel }: Props) {
    const { crew } = usePage<SharedProps>().props;
    const scroller = useRef<HTMLDivElement>(null);
    const box = useRef<HTMLTextAreaElement>(null);
    const address = `/nanos/${nano.id}`;
    const message = useMessage(address, newestOwn(chat.entries, chat.queued), () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );

    const talk = useVoiceChat(`/nanos/${nano.id}`);
    const startTalking = useTalking(`/nanos/${nano.id}`, nano.name);

    const canKeepAt = !chat.goal || message.keepsAt;

    function toggleKeepAt() {
        message.keepAt(!message.keepsAt);
        box.current?.focus();
    }

    const commands: Command[] = [
        {
            name: 'keep-at-it',
            description: message.keepsAt
                ? 'Don’t keep at the next message after all'
                : 'Go on with your next message until it’s done',
            run: toggleKeepAt,
            unavailable: canKeepAt
                ? undefined
                : `${nano.name} already keeps at something for you. End that first, above the message box.`,
        },
        {
            name: 'voice',
            description: 'Talk instead of typing',
            run: () => startTalking?.(),
            unavailable: startTalking
                ? undefined
                : 'You can’t start a voice chat now. Finish speaking your message first, or turn on listening and reading aloud in Settings, under Models > Voice.',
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
    ];

    function reply(answer: Answered) {
        answerWith(address, answer);
        box.current?.focus();
    }

    return (
        <DropZone
            label={`Chat with ${nano.name}`}
            hint="Drop files to add them"
            closed={nano.archived_at !== null}
            onFiles={message.add}
        >
            <ChatHeader nano={nano} chat={chat} openPanel={openPanel} onOpenPanel={onOpenPanel} />
            <Conversation
                nano={nano}
                chat={chat}
                services={services}
                scroller={scroller}
                outgoing={message.outgoing}
                onReply={nano.archived_at ? undefined : reply}
                ideas={
                    !nano.archived_at &&
                    !talk && <Suggestions role={nano.role} message={message} box={box} />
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
                        <CommandCard
                            key={command.id}
                            command={command}
                            chat={`/nanos/${nano.id}`}
                        />
                    ))}
                    {chat.goal && <GoalCard key={chat.goal.id} goal={chat.goal} />}
                    <MessageQueue
                        chat={`/nanos/${nano.id}`}
                        who={nano.name}
                        queue={chat.queue}
                        onLeave={() => box.current?.focus()}
                    />
                    {talk ? (
                        <VoiceChatBar
                            talk={talk}
                            chat={chat}
                            needsAnswer={ownCards(chat.cards).length > 0}
                        />
                    ) : (
                        <Composer
                            name={nano.name}
                            chat={`/nanos/${nano.id}`}
                            working={
                                chat.working || chat.teamwork.is_own || hasOwnAtWork(chat.subagents)
                            }
                            // It has all the time it needs, so there's nothing to wait for...
                            canQueue={chat.queue.is_busy && !message.keepsAt}
                            tools={
                                canKeepAt && (
                                    <KeepAtItButton
                                        isOn={message.keepsAt}
                                        onToggle={toggleKeepAt}
                                    />
                                )
                            }
                            commands={commands}
                            others={crew.filter(({ id }) => id !== nano.id)}
                            onTalk={startTalking}
                            message={message}
                            box={box}
                        />
                    )}
                </>
            )}
        </DropZone>
    );
}
