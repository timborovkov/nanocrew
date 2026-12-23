// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { router, useHttp } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import { newKey, whyRefused } from '@/lib/routines';
import type { WebhookKey } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';
import type { Routine } from '@/lib/types';

/**
 * Lets something outside Nanocrew start a routine.
 *
 * The key only ever comes back from the request that makes it. It's never a prop, because those
 * stay in the browser's history.
 */
export default function WebhookCard({ routine, archived }: Props) {
    const { post, processing, response } = useHttp<Record<string, never>, WebhookKey>({});
    const [error, setError] = useState<string>();
    const url = `/routines/${routine.id}/webhook`;
    const key = newKey(routine, response);
    const refused = whyRefused(routine, archived);

    function open() {
        setError(undefined);
        post(url).catch(() => setError('That didn’t work. Check your connection and try again.'));
    }

    return (
        <section aria-labelledby="webhook" className="space-y-3 rounded-xl border bg-card p-3">
            <div className="space-y-1">
                <h3 id="webhook" className="text-body font-medium">
                    Webhook
                </h3>
                <p className="text-body-sm text-muted-foreground">
                    Lets another app start this routine and send it something to work with.
                </p>
            </div>
            {routine.webhook_id === null ? (
                <Button variant="secondary" size="sm" disabled={processing} onClick={open}>
                    Add webhook
                </Button>
            ) : (
                <>
                    {refused && <p className="text-body-sm text-warning">{refused}</p>}
                    <Secret
                        label="POST to"
                        value={`${window.location.origin}/api/webhooks/${routine.webhook_id}`}
                    />
                    {key ? (
                        <div className="space-y-1.5">
                            <Secret
                                label="With this header"
                                value={`Authorization: Bearer ${key}`}
                            />
                            <p role="status" className="text-body-sm text-warning">
                                Copy it now. You can’t see the key again.
                            </p>
                        </div>
                    ) : (
                        <p className="text-body-sm text-muted-foreground">
                            Its key was shown when you made it. If you lost it, make a new one.
                        </p>
                    )}
                    <div className="flex flex-wrap gap-2">
                        <ConfirmButton
                            label="New key"
                            title="Make a new key?"
                            action="Make a new key"
                            size="sm"
                            disabled={processing}
                            onConfirm={open}
                        >
                            The old key stops working at once.
                        </ConfirmButton>
                        <ConfirmButton
                            label="Remove"
                            title="Remove this webhook?"
                            action="Remove webhook"
                            size="sm"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(url, {
                                    ...inBackground,
                                    ...ifOffline(setError),
                                    onStart: () => setError(undefined),
                                })
                            }
                        >
                            Its address and key stop working at once.
                        </ConfirmButton>
                    </div>
                </>
            )}
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </section>
    );
}

interface Props {
    routine: Routine;
    archived: boolean;
}

function Secret({ label, value }: { label: string; value: string }) {
    return (
        <div>
            <p className="text-label text-muted-foreground">{label}</p>
            <div className="flex items-center gap-1">
                <code className="min-w-0 flex-1 rounded-md bg-muted px-2 py-1.5 font-mono text-label break-all">
                    {value}
                </code>
                <CopyButton label={`Copy ${label.toLowerCase()}`} read={() => value} />
            </div>
        </div>
    );
}
