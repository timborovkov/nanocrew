import { useHttp } from '@inertiajs/react';
import { useEffect, useEffectEvent, useState } from 'react';

import type { GuestTurn } from '@/lib/guest-chat';

/** What a guest and the nano said, read again whenever `seen` is another one. */
export function useGuestTurns(
    address: string,
    seen: unknown,
): { turns?: GuestTurn[]; failure?: string } {
    const { get } = useHttp<Record<string, never>, { turns: GuestTurn[] }>({});
    const [turns, setTurns] = useState<GuestTurn[]>();
    const [hasFailed, setHasFailed] = useState(false);

    const read = useEffectEvent(() => {
        get(address, {
            onSuccess: (answer) => {
                setTurns(answer.turns);
                setHasFailed(false);
            },
            onNetworkError: () => setHasFailed(true),
            onHttpException: () => setHasFailed(true),
        }).catch(() => undefined);
    });

    useEffect(() => read(), [address, seen]);

    // What's there already is still worth more than that...
    return turns
        ? { turns }
        : { failure: hasFailed ? 'That couldn’t be read. Try again.' : undefined };
}
