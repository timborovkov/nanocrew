import { usePage } from '@inertiajs/react';
import { useRef } from 'react';
import type { RefObject } from 'react';

import ArchivedNotice from '@/components/chat/ArchivedNotice';
import Composer from '@/components/chat/Composer';
import Conversation from '@/components/chat/Conversation';
import DropZone from '@/components/chat/DropZone';
import MessageQueue from '@/components/chat/MessageQueue';
import ModelHint from '@/components/models/ModelHint';
import { newestOwn } from '@/lib/chat';
import { addTo, answerWith, useMessage, useOpenChat } from '@/lib/message';
import type { Answered } from '@/lib/replies';
import type { Chat, Nano, Service, SharedProps } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    services: Service[];
}

/** The nano's chat beside a page, without the bar that a chat of its own has. */
export default function PageChat({ nano, chat, services }: Props) {
    const scroller = useRef<HTMLDivElement>(null);
    const box = useRef<HTMLTextAreaElement>(null);
    const address = `/nanos/${nano.id}`;
    const outgoing = useOpenChat(address);

    function reply(answer: Answered) {
        answerWith(address, answer);
        box.current?.focus();
    }

    return (
        <div className="min-h-0 flex-1">
            <DropZone
                label={`Chat with ${nano.name}`}
                hint="Drop files to add them"
                closed={nano.archived_at !== null}
                onFiles={(files) => addTo(address, files)}
            >
                <Conversation
                    nano={nano}
                    chat={chat}
                    services={services}
                    scroller={scroller}
                    outgoing={outgoing}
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
                        <MessageBox nano={nano} chat={chat} scroller={scroller} box={box} />
                    </>
                )}
            </DropZone>
        </div>
    );
}

interface MessageBoxProps extends Pick<Props, 'nano' | 'chat'> {
    scroller: RefObject<HTMLDivElement | null>;
    box: RefObject<HTMLTextAreaElement | null>;
}

/** On its own, because it's drawn again with every key and the chat is long. */
function MessageBox({ nano, chat, scroller, box }: MessageBoxProps) {
    const { crew } = usePage<SharedProps>().props;
    const address = `/nanos/${nano.id}`;
    const message = useMessage(address, newestOwn(chat.entries, chat.queued), () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );

    return (
        <Composer
            name={nano.name}
            chat={address}
            working={chat.working || chat.teamwork.is_own}
            canQueue={chat.queue.is_busy}
            others={crew.filter(({ id }) => id !== nano.id)}
            message={message}
            box={box}
        />
    );
}
