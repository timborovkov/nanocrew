import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { NOT_SAVED, inBackground, inTurn, orSay } from '@/lib/saves';
import type { Server, SharedProps } from '@/lib/types';

/** Which nanos may use a server. */
export default function ServerAccess({ server }: { server: Server }) {
    const { crew } = usePage<SharedProps>().props;
    const chosen = new Set(server.nano_ids);
    const [problem, setProblem] = useState<string>();

    function save(access: Pick<Server, 'all_nanos' | 'nano_ids'>) {
        inTurn((done) =>
            router.patch(
                `/settings/connections/${server.id}`,
                { ...access },
                {
                    ...inBackground,
                    optimistic: (props) => ({
                        server: { ...(props as unknown as { server: Server }).server, ...access },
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
        <section aria-labelledby="access" className="space-y-3">
            <h2 id="access" className="text-body-lg font-medium">
                Who may use it
            </h2>
            <div className="flex items-center justify-between gap-4 rounded-xl bg-card px-4 py-3">
                <Label htmlFor="all-nanos">All your nanos</Label>
                <Switch
                    id="all-nanos"
                    checked={server.all_nanos}
                    onCheckedChange={(checked) =>
                        save({ all_nanos: checked, nano_ids: server.nano_ids })
                    }
                />
            </div>
            {problem && (
                <p role="alert" className="text-body-sm text-destructive">
                    {problem}
                </p>
            )}
            {!server.all_nanos && (
                <ul className="space-y-3 px-4">
                    {crew.map(({ id, name }) => (
                        <li key={id}>
                            <Label className="gap-3 text-body font-normal">
                                <Checkbox
                                    checked={chosen.has(id)}
                                    onCheckedChange={(checked) =>
                                        save({
                                            all_nanos: false,
                                            nano_ids: checked
                                                ? [...server.nano_ids, id]
                                                : server.nano_ids.filter((known) => known !== id),
                                        })
                                    }
                                />
                                {name}
                            </Label>
                        </li>
                    ))}
                    {crew.length === 0 && (
                        <li className="text-body text-muted-foreground">You have no nanos yet.</li>
                    )}
                </ul>
            )}
        </section>
    );
}
