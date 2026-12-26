import { router } from '@inertiajs/react';
import { useEffect, useEffectEvent, useState } from 'react';

/** Looks for apps at Composio, right away if there's something to begin with. What it finds comes with the page's props. */
export function useManagedSearch(first: string | null) {
    const [words, setWords] = useState(first ?? '');
    const [searching, setSearching] = useState(false);
    /** Whether what's there now came without any words. */
    const [popular, setPopular] = useState(true);

    function ask(wanted: string) {
        router.reload({
            only: ['managed'],
            data: { managed: wanted.trim() },
            preserveUrl: true,
            onStart: () => setSearching(true),
            onSuccess: () => setPopular(!wanted.trim()),
            onFinish: () => setSearching(false),
        });
    }

    /** Look for this, or for the most used apps without any words. */
    function look(wanted: string) {
        setWords(wanted);
        ask(wanted);
    }

    const begin = useEffectEvent(() => {
        if (first !== null) {
            ask(first);
        }
    });

    useEffect(() => begin(), []);

    return { words, setWords, searching, popular, look };
}

export type ManagedSearch = ReturnType<typeof useManagedSearch>;
