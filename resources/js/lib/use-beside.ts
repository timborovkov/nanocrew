import { router, usePage } from '@inertiajs/react';

import { BESIDE, besideAddress } from '@/lib/beside';

/** Closes the subagent, coding agent, file or pull request beside a chat, if one is open there. */
export function useBeside(isOpen: boolean): () => void {
    const { url } = usePage();

    return () => {
        if (isOpen) {
            router.visit(besideAddress(url), BESIDE);
        }
    };
}
