import { useRef } from 'react';

import ArchivedNotice from '@/components/chat/ArchivedNotice';
import ChatHeader from '@/components/chat/ChatHeader';
import Composer from '@/components/chat/Composer';
import Conversation from '@/components/chat/Conversation';
import DropZone from '@/components/chat/DropZone';
import MessageQueue from '@/components/chat/MessageQueue';
import ModelHint from '@/components/models/ModelHint';
import { newestOwn } from '@/lib/chat';
import { useMessage } from '@/lib/message';
import { hasOwnAtWork } from '@/lib/subagents';
import type { Answered } from '@/lib/replies';
import type { Chat as ChatData, Nano, Service } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: ChatData;
    services: Service[];
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

export default function Chat({ nano, chat, services, openPanel, onOpenPanel }: Props) {
    const scroller = useRef<HTMLDivElement>(null);
    const box = useRef<HTMLTextAreaElement>(null);
    const message = useMessage(`/nanos/${nano.id}`, newestOwn(chat.entries, chat.queued), () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );

    function reply(answer: Answered) {
        message.reply(answer);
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
            />
            {nano.archived_at ? (
                <ArchivedNotice nano={nano} />
            ) : (
                <>
                    <ModelHint nano={nano} />
                    <MessageQueue
                        chat={`/nanos/${nano.id}`}
                        who={nano.name}
                        queue={chat.queue}
                        onLeave={() => box.current?.focus()}
                    />
                    <Composer
                        name={nano.name}
                        chat={`/nanos/${nano.id}`}
                        working={
                            chat.working || chat.teamwork.is_own || hasOwnAtWork(chat.subagents)
                        }
                        canQueue={chat.queue.is_busy}
                        message={message}
                        box={box}
                    />
                </>
            )}
        </DropZone>
    );
}
