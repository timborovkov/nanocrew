import { usePage } from '@inertiajs/react';
import { useRef } from 'react';

import ArchivedNotice from '@/components/chat/ArchivedNotice';
import Composer from '@/components/chat/Composer';
import Conversation from '@/components/chat/Conversation';
import DropZone from '@/components/chat/DropZone';
import MessageQueue from '@/components/chat/MessageQueue';
import ModelHint from '@/components/models/ModelHint';
import { newestOwn } from '@/lib/chat';
import { answerWith, useMessage } from '@/lib/message';
import type { Answered } from '@/lib/replies';
import type { Chat, Nano, Service, SharedProps } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    services: Service[];
}

/** The nano's chat beside a page, without the bar that a chat of its own has. */
export default function PageChat({ nano, chat, services }: Props) {
    const { crew } = usePage<SharedProps>().props;
    const scroller = useRef<HTMLDivElement>(null);
    const box = useRef<HTMLTextAreaElement>(null);
    const address = `/nanos/${nano.id}`;
    const message = useMessage(address, newestOwn(chat.entries, chat.queued), () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );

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
                onFiles={message.add}
            >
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
                            working={chat.working || chat.teamwork.is_own}
                            canQueue={chat.queue.is_busy}
                            others={crew.filter(({ id }) => id !== nano.id)}
                            message={message}
                            box={box}
                        />
                    </>
                )}
            </DropZone>
        </div>
    );
}
