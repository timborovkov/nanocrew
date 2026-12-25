import ChatBar from '@/components/chat/ChatBar';
import PanelButtons from '@/components/chat/PanelButtons';
import Face from '@/components/Face';
import { chatStatus, ownCards } from '@/lib/chat';
import type { Chat, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

export default function ChatHeader({ nano, chat, openPanel, onOpenPanel }: Props) {
    const { name, role } = nano;

    return (
        <ChatBar
            face={<Face nano={nano} className="size-8" busy={chat.working} />}
            name={name}
            role={role}
            status={nano.archived_at ? 'Archived' : chatStatus(chat)}
            needsOwner={ownCards(chat.cards).length > 0}
        >
            <PanelButtons openPanel={openPanel} onOpenPanel={onOpenPanel} />
        </ChatBar>
    );
}
