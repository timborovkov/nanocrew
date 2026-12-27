import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import type { Changes } from '@/lib/types';

/** What was loaded: nothing yet, what a pull request changes, or `failed`. */
type Loaded = Changes | 'failed' | undefined;

/**
 * What the open pull request changes. It can be a lot, so it only loads for whoever has it in front of them, and
 * only this holds it: it's taken out of the page and the browser's history right away, and gone once this is.
 */
export function useChanges(): { changes: Loaded; load: () => void } {
    const [changes, setChanges] = useState<Loaded>();
    const [round, setRound] = useState(0);

    useEffect(() => {
        let cancel: (() => void) | undefined;

        router.reload({
            only: ['changes'],
            onCancelToken: (token) => {
                cancel = token.cancel;
            },
            onSuccess: ({ props }) => {
                setChanges((props.changes as Changes | null | undefined) ?? 'failed');
                router.replaceProp('changes', null);
            },
            onFinish: ({ cancelled }) => {
                if (!cancelled) {
                    setChanges((loaded) => loaded ?? 'failed');
                }
            },
        });

        return () => cancel?.();
    }, [round]);

    return {
        changes,
        load: () => {
            setChanges(undefined);
            setRound((count) => count + 1);
        },
    };
}
