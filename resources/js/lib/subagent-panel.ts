import { router, usePage } from '@inertiajs/react';

import { BESIDE, subagentAddress } from '@/lib/subagents';
import type { OpenedSubagent } from '@/lib/types';

/** Closes the subagent beside a chat, if one is open there. */
export function useSubagent(opened: OpenedSubagent | null): () => void {
    const { url } = usePage();

    return () => {
        if (opened) {
            router.visit(subagentAddress(url), BESIDE);
        }
    };
}
