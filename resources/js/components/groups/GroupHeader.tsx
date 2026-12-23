import { SlidersHorizontalIcon } from 'lucide-react';

import BarButton from '@/components/chat/BarButton';
import ChatBar from '@/components/chat/ChatBar';
import GroupFace from '@/components/groups/GroupFace';
import { groupStatus } from '@/lib/groups';
import type { Group, GroupChat } from '@/lib/types';

interface Props {
    group: Group;
    chat: GroupChat;
    settingsOpen: boolean;
    onToggleSettings: () => void;
}

export default function GroupHeader({ group, chat, settingsOpen, onToggleSettings }: Props) {
    return (
        <ChatBar
            face={<GroupFace members={chat.members} className="size-6" />}
            name={group.name}
            status={groupStatus(chat)}
            needsOwner={chat.members.some(({ cards }) => cards.length > 0)}
        >
            <BarButton
                icon={SlidersHorizontalIcon}
                label="Group settings"
                isOpen={settingsOpen}
                onClick={onToggleSettings}
            />
        </ChatBar>
    );
}
