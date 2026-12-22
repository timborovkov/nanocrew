// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { router, useHttp } from '@inertiajs/react';

import ConfirmButton from '@/components/ConfirmButton';
import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import { inBackground } from '@/lib/saves';
import type { Routine } from '@/lib/types';

/**
 * Lets something outside Nanocrew start a routine.
 *
 * The key only ever comes back from the request that makes it. It's never a prop, because those
 * stay in the browser's history.
 */
export default function WebhookCard({ routine }: { routine: Routine }) {
    const { post, processing, response, hasErrors } = useHttp<Record<string, never>, Key>({});
    const url = `/routines/${routine.id}/webhook`;
    const open = () => void post(url).catch(() => undefined);
    const key = routine.webhook_id ? response?.key : undefined;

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
                            onConfirm={() => router.delete(url, inBackground)}
                        >
                            Its address and key stop working at once.
                        </ConfirmButton>
                    </div>
                </>
            )}
            {hasErrors && (
                <p role="alert" className="text-body-sm text-destructive">
                    That didn’t work. Try again.
                </p>
            )}
        </section>
    );
}

interface Key {
    key: string;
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
