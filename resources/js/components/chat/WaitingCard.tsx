import { router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { inBackground } from '@/lib/saves';
import type { Nano } from '@/lib/types';

/** Someone else has to answer first. What they're asked is only for them. */
export default function WaitingCard({ nano, person }: { nano: Nano; person: string }) {
    return (
        <section
            aria-label={`Waiting for ${person}`}
            className="max-w-[39rem] space-y-3 rounded-2xl bg-muted px-4 py-3"
        >
            <div>
                <p className="text-body font-medium break-words">Waiting for {person}</p>
                <p className="text-body-sm break-words text-muted-foreground">
                    {nano.name} needs {person}’s OK before it can go on. If you stop it, what it
                    asked for won’t happen.
                </p>
            </div>
            <Button
                variant="secondary"
                onClick={() => router.post(`/nanos/${nano.id}/stop`, {}, inBackground)}
            >
                Stop {nano.name}
            </Button>
        </section>
    );
}
