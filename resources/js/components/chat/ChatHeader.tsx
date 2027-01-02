import { useState } from 'react';

import ChatActions, { ChatActionItems, ChatDialogs } from '@/components/chat/ChatActions';
import type { Asked } from '@/components/chat/ChatActions';
import ChatBar from '@/components/chat/ChatBar';
import PanelButtons from '@/components/chat/PanelButtons';
import Face from '@/components/Face';
import { chatStatus, ownCards } from '@/lib/chat';
import { titleOf } from '@/lib/side-chats';
import type { Chat, Nano, OpenedSideChat } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    sideChat: OpenedSideChat | null;
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

export default function ChatHeader({ nano, chat, sideChat, openPanel, onOpenPanel }: Props) {
    // With the chat it's about, so it doesn't open again in the next one...
    const [asked, setAsked] = useState<{ what: Asked; chatId?: number }>();
    const actions = {
        nano,
        sideChat,
        onAsk: (what: Asked) => setAsked({ what, chatId: sideChat?.id }),
    };
    // Another chat goes by its own name, and the face says whose it is...
    const name = sideChat ? titleOf(sideChat) : nano.name;
    const role = sideChat ? `with ${nano.name}` : nano.role;

    return (
        <ChatBar
            face={<Face nano={nano} className="size-8" busy={chat.working} />}
            name={name}
            role={role}
            status={nano.archived_at ? 'Archived' : chatStatus(chat)}
            needsOwner={ownCards(chat.cards).length > 0}
        >
            <ChatActions {...actions} />
            <PanelButtons
                openPanel={openPanel}
                onOpenPanel={onOpenPanel}
                actions={<ChatActionItems {...actions} />}
            />
            {sideChat && (
                <ChatDialogs
                    nano={nano}
                    sideChat={sideChat}
                    asked={asked?.chatId === sideChat.id ? asked.what : undefined}
                    onClose={() => setAsked(undefined)}
                />
            )}
        </ChatBar>
    );
}
