import { router } from '@inertiajs/react';
import { useState } from 'react';

/** Looks for apps at Composio. What it finds comes with the page's props. */
export function useManagedSearch() {
    const [words, setWords] = useState('');
    const [searching, setSearching] = useState(false);

    /** Look for this, or for the most used apps without any words. */
    function look(wanted: string) {
        setWords(wanted);
        router.reload({
            only: ['managed'],
            data: { managed: wanted.trim() },
            preserveUrl: true,
            onStart: () => setSearching(true),
            onFinish: () => setSearching(false),
        });
    }

    return { words, setWords, searching, look };
}

export type ManagedSearch = ReturnType<typeof useManagedSearch>;
