import { router, useHttp } from '@inertiajs/react';
import { useState } from 'react';

import CopyLine from '@/components/CopyLine';
import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { newKey, whyRefused } from '@/lib/routines';
import type { WebhookKey } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    archived: boolean;
}

/**
 * Lets something outside Nanocrew start a routine.
 *
 * The key only ever comes back from the request that makes it. It's never a prop, because those
 * stay in the browser's history.
 */
export default function WebhookCard({ routine, archived }: Props) {
    const { post, processing, response } = useHttp<Record<string, never>, WebhookKey>({});
    const [problem, setProblem] = useState<string>();
    const url = `/routines/${routine.id}/webhook`;

    function makeKey() {
        setProblem(undefined);
        post(url).catch(() => setProblem('That didn’t work. Check your connection and try again.'));
    }

    function remove() {
        router.delete(url, {
            ...inBackground,
            ...ifOffline(setProblem),
            onStart: () => setProblem(undefined),
        });
    }

    return (
        <section aria-labelledby="webhook" className="space-y-3 text-body-sm">
            <header>
                <h3 id="webhook" className="text-body font-medium">
                    Webhook
                </h3>
                <p className="text-muted-foreground">
                    Lets another app start this routine and send it something to work with.
                </p>
            </header>
            {routine.webhook_id ? (
                <>
                    <Address
                        id={routine.webhook_id}
                        secret={newKey(routine, response)}
                        refused={whyRefused(routine, archived)}
                    />
                    <div className="flex flex-wrap gap-2">
                        <ConfirmButton
                            size="sm"
                            label="New key"
                            title="Make a new key?"
                            action="Make a new key"
                            disabled={processing}
                            onConfirm={makeKey}
                        >
                            The old key stops working at once.
                        </ConfirmButton>
                        <ConfirmButton
                            size="sm"
                            label="Remove"
                            title="Remove this webhook?"
                            action="Remove webhook"
                            disabled={processing}
                            onConfirm={remove}
                        >
                            Its address and key stop working at once.
                        </ConfirmButton>
                    </div>
                </>
            ) : (
                <Button variant="secondary" size="sm" disabled={processing} onClick={makeKey}>
                    Add webhook
                </Button>
            )}
            <Problem text={problem} />
        </section>
    );
}

interface AddressProps {
    id: string;
    /** Only there right after it was made. */
    secret?: string;
    /** Why every call is turned down for now. */
    refused?: string;
}

/** What the other app needs to know. */
function Address({ id, secret, refused }: AddressProps) {
    return (
        <>
            {refused && <p className="text-warning">{refused}</p>}
            <CopyLine label="POST to" text={`${window.location.origin}/api/webhooks/${id}`} />
            {secret ? (
                <div className="space-y-1.5">
                    <CopyLine label="With this header" text={`Authorization: Bearer ${secret}`} />
                    <p role="status" className="text-warning">
                        Copy it now. You can’t see the key again.
                    </p>
                </div>
            ) : (
                <p className="text-muted-foreground">
                    Its key was shown when you made it. If you lost it, make a new one.
                </p>
            )}
        </>
    );
}
