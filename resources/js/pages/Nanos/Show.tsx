import { Head } from '@inertiajs/react';
import { XIcon } from 'lucide-react';
import { useState } from 'react';

import Chat from '@/components/chat/Chat';
import { Button } from '@/components/ui/button';
import type { Chat as ChatData, Nano, Service } from '@/lib/types';
import { useWatching } from '@/lib/watching';
import { PANELS } from '@/panels';

const focusOn = (panel: HTMLElement | null) => panel?.focus();

export default function Show({
    nano,
    chat,
    services,
}: {
    nano: Nano;
    chat: ChatData;
    services: Service[];
}) {
    const [openPanel, setOpenPanel] = useState<string | null>(null);
    useWatching(nano.id);
    const panel = PANELS.find(({ id }) => id === openPanel);

    return (
        <div className="flex h-full">
            <Head title={nano.name} />
            <Chat
                key={nano.id}
                nano={nano}
                chat={chat}
                services={services}
                openPanel={openPanel}
                onOpenPanel={setOpenPanel}
            />
            {panel && (
                <aside
                    // Another panel is a new one, so that gets the focus too...
                    key={panel.id}
                    ref={focusOn}
                    tabIndex={-1}
                    aria-label={panel.label}
                    className="fixed inset-0 z-20 flex flex-col bg-background outline-none lg:static lg:w-96 lg:shrink-0 lg:border-l"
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
