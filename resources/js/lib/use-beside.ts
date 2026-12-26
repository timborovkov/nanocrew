import { router, usePage } from '@inertiajs/react';

import { BESIDE, besideAddress } from '@/lib/beside';

/** Closes the subagent or file beside a chat, if one is open there. */
export function useBeside(isOpen: boolean): () => void {
    const { url } = usePage();

    return () => {
        if (isOpen) {
            router.visit(besideAddress(url), BESIDE);
        }
    };
}
