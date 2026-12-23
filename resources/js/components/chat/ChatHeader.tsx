// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { Link } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';

import Glyph from '@/components/Glyph';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import type { Chat, Nano } from '@/lib/types';
import { cn } from '@/lib/utils';
import { PANELS } from '@/panels';

interface Props {
    nano: Nano;
    chat: Chat;
    openPanel: string | null;
    onOpenPanel: (id: string | null) => void;
}

/** Floats over the messages, which scroll away underneath it. */
export default function ChatHeader({ nano, chat, openPanel, onOpenPanel }: Props) {
    const status = nano.archived_at ? 'Archived' : statusText(chat);

    return (
        <>
            <div
                aria-hidden="true"
                className="header-fade pointer-events-none absolute inset-x-0 top-0 z-10 h-(--chat-top-clearance)"
            />
            <header className="pointer-events-none absolute inset-x-0 top-0 z-10 grid grid-cols-[1fr_minmax(0,auto)_1fr] items-center gap-2 px-3 pt-2 pb-3 md:px-5.5 [&>*>*]:pointer-events-auto">
                <div>
                    <Link
                        href="/"
                        aria-label="Back to your crew"
                        className={cn(
                            buttonVariants({ variant: 'floating', size: 'icon-lg' }),
                            'md:hidden',
                        )}
                    >
                        <ChevronLeftIcon />
                    </Link>
                </div>
                <div className="min-w-0">
                    <div className="glass flex h-9 min-w-0 items-center gap-2 rounded-full pr-3.5 pl-2">
                        <Glyph
                            seed={nano.glyph}
                            color={nano.color}
                            className="size-6"
                            busy={chat.working}
                        />
                        <h1 className="truncate text-body-lg font-medium">{nano.name}</h1>
                        {nano.role && (
                            <p className="hidden truncate text-label text-muted-foreground md:block">
                                {nano.role}
                            </p>
                        )}
                        <p
                            role="status"
                            className={cn(
                                'shrink-0 text-label text-muted-foreground',
                                status === 'Ready' && 'sr-only',
                            )}
                        >
                            {status}
                        </p>
                    </div>
                </div>
                <div className="flex items-center gap-2 justify-self-end">
                    {PANELS.map(({ id, label, icon: Icon }) => (
                        <Button
                            key={id}
                            variant="floating"
                            size="icon-lg"
                            aria-label={label}
                            aria-pressed={openPanel === id}
                            onClick={() => onOpenPanel(openPanel === id ? null : id)}
                        >
                            <Icon />
                        </Button>
                    ))}
                </div>
            </header>
        </>
    );
}

function statusText(chat: Chat): string {
    if (chat.approvals.length > 0) {
        return 'Needs your OK';
    }

    if (chat.waiting_for) {
        return `Waiting for ${chat.waiting_for}`;
    }

    return chat.working ? 'Working' : 'Ready';
}
