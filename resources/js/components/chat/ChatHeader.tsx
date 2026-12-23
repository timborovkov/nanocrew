import { ArchiveIcon, CircleAlertIcon, EllipsisIcon } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import PanelButtons from '@/components/chat/PanelButtons';
import Glyph from '@/components/Glyph';
import PageHeader from '@/components/PageHeader';
import { wantsTakeover } from '@/lib/screen';
import type { Chat, Nano } from '@/lib/types';
import { cn } from '@/lib/utils';

type Status = 'Archived' | 'Needs you' | 'Needs your OK' | 'Working' | 'Ready';

const STATUS_ICONS: Partial<Record<Status, LucideIcon>> = {
    Archived: ArchiveIcon,
    'Needs you': CircleAlertIcon,
    'Needs your OK': CircleAlertIcon,
    Working: EllipsisIcon,
};

interface Props {
    nano: Nano;
    chat: Chat;
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

export default function ChatHeader({ nano, chat, openPanel, onOpenPanel }: Props) {
    const { name, role, glyph, color } = nano;
    const status = statusOf(nano, chat);
    const StatusIcon = STATUS_ICONS[status];

    return (
        <PageHeader>
            <div className="@container flex min-w-0 flex-1 items-center gap-2">
                <Glyph seed={glyph} color={color} className="size-6" busy={chat.working} />
                <h1 className="truncate text-body font-medium">{name}</h1>
                {role && (
                    <p className="hidden min-w-0 shrink-9999 truncate text-body-sm text-muted-foreground @xl/header:block">
                        {role}
                    </p>
                )}
                <p
                    role="status"
                    className={cn('shrink-0 text-body-sm text-muted-foreground', {
                        'sr-only': status === 'Ready',
                        'text-status-working': status === 'Working',
                        'text-warning': status.startsWith('Needs'),
                    })}
                >
                    {/* Next to a name on a phone, there's only room for a sign of it... */}
                    {StatusIcon && <StatusIcon aria-hidden="true" className="size-4 @3xs:hidden" />}
                    <span className="@max-3xs:sr-only">{status}</span>
                </p>
            </div>
            <PanelButtons openPanel={openPanel} onOpenPanel={onOpenPanel} />
        </PageHeader>
    );
}

function statusOf(nano: Nano, { cards, working }: Chat): Status {
    if (nano.archived_at) {
        return 'Archived';
    }

    const own = cards.filter(({ person }) => person === null);

    if (own.length > 0) {
        return own.every(({ questions }) => wantsTakeover(questions))
            ? 'Needs you'
            : 'Needs your OK';
    }

    return working ? 'Working' : 'Ready';
}
