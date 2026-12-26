import { router } from '@inertiajs/react';
import { useState } from 'react';

import GitHubPermissions from '@/components/connections/GitHubPermissions';
import SwitchField from '@/components/SwitchField';
import { GIT_HINT } from '@/lib/connections';
import { NOT_SAVED, inBackground, inTurn, orSay } from '@/lib/saves';
import type { Server } from '@/lib/types';

/** Whether the token for GitHub also signs in git and gh on the computers of nanos. */
export default function GitAccess({ server }: { server: Server }) {
    const [problem, setProblem] = useState<string>();

    function save(on_computers: boolean) {
        inTurn((done) =>
            router.patch(
                `/settings/connections/${server.id}`,
                { on_computers },
                {
                    ...inBackground,
                    optimistic: (props) => ({
                        server: {
                            ...(props as unknown as { server: Server }).server,
                            on_computers,
                        },
                    }),
                    ...orSay(setProblem),
                    onSuccess: () => setProblem(undefined),
                    onError: () => setProblem(NOT_SAVED),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <section aria-labelledby="git" className="space-y-4">
            <h2 id="git" className="text-heading3 font-medium">
                Git on their computers
            </h2>
            <SwitchField
                label="Sign in git and gh with this token"
                hint={GIT_HINT}
                error={problem}
                checked={server.on_computers === true}
                onChange={save}
            />
            <GitHubPermissions />
        </section>
    );
}
