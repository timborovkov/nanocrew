import { router } from '@inertiajs/react';
import { useState } from 'react';

/** Looks for apps at Composio. What it finds comes with the page's props. */
export function useManagedSearch() {
    const [words, setWords] = useState('');
    const [searching, setSearching] = useState(false);
    /** Whether what's there now came without any words. */
    const [popular, setPopular] = useState(true);

    /** Look for this, or for the most used apps without any words. */
    function look(wanted: string) {
        setWords(wanted);
        router.reload({
            only: ['managed'],
            data: { managed: wanted.trim() },
            preserveUrl: true,
            onStart: () => setSearching(true),
            onSuccess: () => setPopular(!wanted.trim()),
            onFinish: () => setSearching(false),
        });
    }

    return { words, setWords, searching, popular, look };
}

export type ManagedSearch = ReturnType<typeof useManagedSearch>;
