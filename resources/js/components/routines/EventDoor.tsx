import { router, useHttp } from '@inertiajs/react';
import { useState } from 'react';
import type { ReactNode } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { newKey } from '@/lib/routines';
import type { Door, NewKey } from '@/lib/routines';
import { ifOffline, inBackground } from '@/lib/saves';

interface Props {
    title: string;
    intro: string;
    /** Where a key is made, and where this is taken away. */
    url: string;
    door: Door;
    /** What it's called on its buttons. */
    noun: 'webhook' | 'GitHub';
    /** What its key is called where it goes. */
    keyName: 'key' | 'secret';
    /** Why every call is turned down for now. */
    refused?: string;
    /** What the other app needs to know. The key is only there right after it was made. */
    children: (key: string | undefined) => ReactNode;
}

/**
 * Lets something outside Nanocrew start a routine.
 *
 * The key only ever comes back from the request that makes it. It's never a prop, because those
 * stay in the browser's history.
 */
export default function EventDoor(props: Props) {
    const { title, intro, url, door, noun, keyName, refused, children } = props;
    const { post, processing, response } = useHttp<Record<string, never>, NewKey>({});
    const [problem, setProblem] = useState<string>();
    const key = newKey(door, response);
    const headingId = `${noun.toLowerCase()}-door`;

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
        <section aria-labelledby={headingId} className="space-y-3 text-body-sm">
            <header>
                <h3 id={headingId} className="text-body font-medium">
                    {title}
                </h3>
                <p className="text-muted-foreground">{intro}</p>
            </header>
            {door.id ? (
                <>
                    {refused && <p className="text-warning">{refused}</p>}
                    {children(key)}
                    <KeyNote isNew={key !== undefined} hasKey={door.hasKey} keyName={keyName} />
                    <div className="flex flex-wrap gap-2">
                        {door.hasKey ? (
                            <ConfirmButton
                                size="sm"
                                label={`New ${keyName}`}
                                title={`Make a new ${keyName}?`}
                                action={`Make a new ${keyName}`}
                                disabled={processing}
                                onConfirm={makeKey}
                            >
                                The old {keyName} stops working at once.
                            </ConfirmButton>
                        ) : (
                            <Button
                                variant="secondary"
                                size="sm"
                                disabled={processing}
                                onClick={makeKey}
                            >
                                Make its {keyName}
                            </Button>
                        )}
                        <ConfirmButton
                            size="sm"
                            label={`Remove ${noun}`}
                            title={`Remove ${noun === 'GitHub' ? 'GitHub' : 'this webhook'}?`}
                            action={`Remove ${noun}`}
                            disabled={processing}
                            onConfirm={remove}
                        >
                            Its address and {keyName} stop working at once.
                        </ConfirmButton>
                    </div>
                </>
            ) : (
                <Button variant="secondary" size="sm" disabled={processing} onClick={makeKey}>
                    Add {noun}
                </Button>
            )}
            <Problem text={problem} />
        </section>
    );
}

interface KeyNoteProps {
    isNew: boolean;
    hasKey: boolean;
    keyName: string;
}

function KeyNote({ isNew, hasKey, keyName }: KeyNoteProps) {
    if (isNew) {
        return (
            <p role="status" className="text-warning">
                Copy it now. You can’t see the {keyName} again.
            </p>
        );
    }

    return hasKey ? (
        <p className="text-muted-foreground">
            Its {keyName} was shown when you made it. If you lost it, make a new one.
        </p>
    ) : (
        <p className="text-warning">
            It needs a {keyName} before anything can start this routine. You see it once, when you
            make it.
        </p>
    );
}
