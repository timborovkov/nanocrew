import ChatBar from '@/components/chat/ChatBar';
import PanelButtons from '@/components/chat/PanelButtons';
import Glyph from '@/components/Glyph';
import { chatStatus, ownCards } from '@/lib/chat';
import type { Chat, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    chat: Chat;
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

export default function ChatHeader({ nano, chat, openPanel, onOpenPanel }: Props) {
    const { name, role, glyph, color } = nano;

    return (
        <ChatBar
            face={<Glyph seed={glyph} color={color} className="size-6" busy={chat.working} />}
            name={name}
            role={role}
            status={nano.archived_at ? 'Archived' : chatStatus(chat)}
            needsOwner={ownCards(chat.cards).length > 0}
        >
            <PanelButtons openPanel={openPanel} onOpenPanel={onOpenPanel} />
        </ChatBar>
    );
}
