import { Head } from '@inertiajs/react';
import { useState } from 'react';

import Chat from '@/components/chat/Chat';
import SidePanel from '@/components/SidePanel';
import type { Chat as ChatData, Nano, Service } from '@/lib/types';
import { useWatching } from '@/lib/watching';
import { PANELS } from '@/panels';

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
    useWatching(`/nanos/${nano.id}`);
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
                <SidePanel key={panel.id} label={panel.label} onClose={() => setOpenPanel(null)}>
                    <panel.Content key={nano.id} nano={nano} />
                </SidePanel>
            )}
        </div>
    );
}
