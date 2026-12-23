import { useRef } from 'react';

import ArchivedNotice from '@/components/chat/ArchivedNotice';
import ChatHeader from '@/components/chat/ChatHeader';
import Composer from '@/components/chat/Composer';
import Conversation from '@/components/chat/Conversation';
import DropZone from '@/components/chat/DropZone';
import ModelHint from '@/components/models/ModelHint';
import { useMessage } from '@/lib/message';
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
    const message = useMessage(nano.id, () =>
        scroller.current?.scrollTo({ top: scroller.current.scrollHeight }),
    );

    return (
        <DropZone
            label={`Chat with ${nano.name}`}
            hint="Drop files to add them"
            closed={nano.archived_at !== null}
            onFiles={message.add}
        >
            <ChatHeader nano={nano} chat={chat} openPanel={openPanel} onOpenPanel={onOpenPanel} />
            <Conversation nano={nano} chat={chat} services={services} scroller={scroller} />
            {nano.archived_at ? (
                <ArchivedNotice nano={nano} />
            ) : (
                <>
                    <div className="relative z-10 pb-7 empty:hidden">
                        <ModelHint nano={nano} />
                    </div>
                    <Composer nano={nano} working={chat.working} message={message} />
                </>
            )}
        </DropZone>
    );
}
