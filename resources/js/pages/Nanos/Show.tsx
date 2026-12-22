import { Head } from '@inertiajs/react';
import { XIcon } from 'lucide-react';
import { useState } from 'react';

import Composer from '@/components/chat/Composer';
import Conversation from '@/components/chat/Conversation';
import Glyph from '@/components/Glyph';
import ModelHint from '@/components/models/ModelHint';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import type { Chat, Nano } from '@/lib/types';
import { PANELS } from '@/panels';

export default function Show({ nano, chat }: { nano: Nano; chat: Chat }) {
    const [openPanel, setOpenPanel] = useState<string | null>(null);
    const panel = PANELS.find(({ id }) => id === openPanel);

    return (
        <div className="flex h-full">
            <Head title={nano.name} />
            <section aria-label={`Chat with ${nano.name}`} className="flex min-w-0 flex-1 flex-col">
                <PageHeader>
                    <Glyph seed={nano.id} className="size-8" busy={chat.working} />
                    <div className="min-w-0 flex-1">
                        <h1 className="truncate text-body-lg font-medium">{nano.name}</h1>
                        <p className="text-label text-muted-foreground" role="status">
                            {statusText(chat)}
                        </p>
                    </div>
                    {PANELS.map(({ id, label, icon: Icon }) => (
                        <Button
                            key={id}
                            variant="ghost"
                            size="icon"
                            aria-label={label}
                            aria-pressed={openPanel === id}
                            onClick={() => setOpenPanel(openPanel === id ? null : id)}
                        >
                            <Icon />
                        </Button>
                    ))}
                </PageHeader>
                <Conversation key={nano.id} nano={nano} chat={chat} />
                <ModelHint nano={nano} />
                <Composer key={`composer-${nano.id}`} nano={nano} working={chat.working} />
            </section>
            {panel && (
                <aside
                    aria-label={panel.label}
                    className="fixed inset-0 z-20 flex flex-col bg-background lg:static lg:w-96 lg:shrink-0 lg:border-l"
                >
                    <header className="flex h-14 shrink-0 items-center border-b px-4">
                        <h2 className="flex-1 text-body-lg font-medium">{panel.label}</h2>
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label={`Close ${panel.label}`}
                            onClick={() => setOpenPanel(null)}
                        >
                            <XIcon />
                        </Button>
                    </header>
                    <div className="min-h-0 flex-1 overflow-y-auto">
                        <panel.Content key={nano.id} nano={nano} />
                    </div>
                </aside>
            )}
        </div>
    );
}

function statusText(chat: Chat): string {
    if (chat.approvals.length > 0) {
        return 'Needs your OK';
    }

    return chat.working ? 'Working' : 'Ready';
}
