import { router } from '@inertiajs/react';

import ChatCard from '@/components/chat/ChatCard';
import { Button } from '@/components/ui/button';
import { inBackground } from '@/lib/saves';
import type { Nano } from '@/lib/types';

/** Someone else has to answer first. What they're asked is only for them. */
export default function WaitingCard({ nano, person }: { nano: Nano; person: string }) {
    const title = `Waiting for ${person}`;

    return (
        <ChatCard
            label={title}
            title={title}
            actions={
                <Button
                    variant="secondary"
                    onClick={() => router.post(`/nanos/${nano.id}/stop`, {}, inBackground)}
                >
                    Stop {nano.name}
                </Button>
            }
        >
            <p>
                {nano.name} needs {person}’s OK before it can go on. If you stop it, what it asked
                for won’t happen.
            </p>
        </ChatCard>
    );
}
