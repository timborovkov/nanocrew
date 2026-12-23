import { router } from '@inertiajs/react';
import { useState } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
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
                optimistic: (props) => ({
                    server: { ...(props as unknown as { server: Server }).server, ...access },
                }),
                ...orSay(setProblem),
                onSuccess: () => setProblem(undefined),
                onError: () => setProblem(NOT_SAVED),
                onFinish: done,
            }),
        );
    }

    return (
        <section aria-labelledby="access" className="space-y-3">
            <h2 id="access" className="text-body-lg font-medium">
                Who may use it
            </h2>
            <p className="text-body-sm text-muted-foreground">
                Your nanos only use it for you. In a shared space, everyone reads what a nano writes
                from it, and it asks you each time unless you always allow a tool.
            </p>
            <NanoChoice access={server} onChange={save} />
            {problem && (
                <p role="alert" className="text-body-sm text-destructive">
                    {problem}
                </p>
            )}
        </section>
    );
}
