import { router } from '@inertiajs/react';
import { useState } from 'react';

import Setting from '@/components/settings/Setting';
import NanoChoice from '@/components/connections/NanoChoice';
import Problem from '@/components/Problem';
import { NOT_SAVED, inBackground, inTurn, orSay } from '@/lib/saves';
import type { Server } from '@/lib/types';

/** Which nanos may use a server. */
export default function ServerAccess({ server }: { server: Server }) {
    const [problem, setProblem] = useState<string>();

    function save({ all_nanos, nano_ids }: Pick<Server, 'all_nanos' | 'nano_ids'>) {
        const access = { all_nanos, nano_ids };

        inTurn((done) =>
            router.patch(`/settings/connections/${server.id}`, access, {
                ...inBackground,
                optimistic: ({ server: current }) => ({
                    server: { ...(current as Server), ...access },
                }),
                ...orSay(setProblem),
                onSuccess: () => setProblem(undefined),
                onError: () => setProblem(NOT_SAVED),
                onFinish: done,
            }),
        );
    }

    return (
        <Setting
            id="access"
            title="Who may use it"
            about="Your nanos only use it for you. In a shared space, everyone reads what a nano writes from it, and it asks you each time unless you always allow a tool."
            className="space-y-4"
        >
            <NanoChoice access={server} onChange={save} />
            <Problem text={problem} />
        </Setting>
    );
}
