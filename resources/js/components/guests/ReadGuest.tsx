import { router } from '@inertiajs/react';

import GuestTurns from '@/components/guests/GuestTurns';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { useGuestTurns } from '@/lib/use-guest-turns';
import type { Guest } from '@/lib/guests';
import { reveal } from '@/lib/reveal';
import { inBackground } from '@/lib/saves';

interface Props {
    /** It comes again with every change to what they say, and then this reads that. */
    guest: Guest;
    nanoName: string;
}

/** What a guest and the nano said, for whoever pays for it. */
export default function ReadGuest({ guest, nanoName }: Props) {
    const name = reveal(guest.name);
    const address = `/guests/${guest.id}/chat`;
    const { turns, failure } = useGuestTurns(address, guest);

    if (failure) {
        return <Problem text={failure} />;
    }

    if (!turns) {
        return <Spinner />;
    }

    const isWorking = turns.some(
        ({ progress }) => progress === 'working' || progress === 'waiting',
    );

    return (
        <div className="space-y-3 rounded-xl bg-background p-3">
            {turns.length === 0 ? (
                <p className="text-body-sm text-muted-foreground">Nothing yet.</p>
            ) : (
                <GuestTurns turns={turns} nano={nanoName} reader="you" writer={name} />
            )}
            {isWorking && (
                <Button
                    variant="outline"
                    size="sm"
                    onClick={() => router.delete(address, inBackground)}
                >
                    Stop {nanoName}
                </Button>
            )}
        </div>
    );
}
