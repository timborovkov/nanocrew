import { Link } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';
import { useState } from 'react';

import { foldChats, titleOf } from '@/lib/side-chats';
import type { Member, SideChat } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    nano: Member;
    /** Where someone is, or already on their way to. */
    path: string;
    onOpen: () => void;
}

const row =
    'flex h-8 w-full items-center gap-2 rounded-lg px-2.5 text-left text-body-sm outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:h-11 max-md:text-body';

/** The other chats with a nano, under its row. It has none until someone opens a second one. */
export default function SideChats({ nano, path, onOpen }: Props) {
    const [isUnfolded, setUnfolded] = useState(false);
    const { shown, folded } = foldChats(nano.chats, path);

    if (shown.length + folded.length === 0) {
        return null;
    }

    return (
        <ul aria-label={`Other chats with ${nano.name}`} className="mt-0.5 mb-1 ml-13 max-md:ml-17">
            {[...shown, ...(isUnfolded ? folded : [])].map((chat) => (
                <li key={chat.id}>
                    <Entry chat={chat} isOpen={path === `/chats/${chat.id}`} onOpen={onOpen} />
                </li>
            ))}
            {folded.length > 0 && (
                <li>
                    <button
                        type="button"
                        aria-expanded={isUnfolded}
                        className={cn(
                            row,
                            'text-muted-foreground hover:bg-sidebar-accent/60 hover:text-foreground',
                        )}
                        onClick={() => setUnfolded(!isUnfolded)}
                    >
                        <ChevronRightIcon
                            className={cn(
                                'size-3.5 transition-transform duration-100',
                                isUnfolded && '-rotate-90',
                            )}
                        />
                        {isUnfolded ? 'Show fewer' : `${folded.length} more`}
                    </button>
                </li>
            )}
        </ul>
    );
}

const activity = {
    ready: '',
    working: 'Working',
    waiting: 'Needs your OK',
    takeover: 'Needs you',
};

interface EntryProps {
    chat: SideChat;
    isOpen: boolean;
    onOpen: () => void;
}

function Entry({ chat, isOpen, onOpen }: EntryProps) {
    const { status, opened_by: openedBy } = chat;
    // They look at what's open, and the server may not know yet...
    const isUnread = chat.unread && !isOpen;
    const note = activity[status] || openedBy;

    return (
        <Link
            href={`/chats/${chat.id}`}
            onStart={onOpen}
            aria-current={isOpen ? 'page' : undefined}
            draggable={false}
            className={cn(
                row,
                'text-muted-foreground not-aria-[current=page]:hover:bg-sidebar-accent/60 hover:text-foreground aria-[current=page]:text-foreground',
                isUnread && 'font-medium text-foreground',
            )}
        >
            <span className="min-w-0 flex-1 truncate">{titleOf(chat)}</span>
            {note && (
                <span
                    className={cn('max-w-1/2 shrink-0 truncate text-label text-muted-foreground', {
                        'text-status-working': status === 'working',
                        'text-warning': status === 'waiting' || status === 'takeover',
                    })}
                >
                    {note}
                </span>
            )}
            {isUnread && (
                <span className="size-2 shrink-0 rounded-full bg-primary">
                    <span className="sr-only">Unread</span>
                </span>
            )}
        </Link>
    );
}
