import { router } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import RenamePasskey from '@/components/login/RenamePasskey';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { makePasskey, passkeySupport } from '@/lib/passkeys';
import type { NewPasskey } from '@/lib/passkeys';
import { deviceName } from '@/lib/push';
import { inBackground, orSay } from '@/lib/saves';
import { shortDate, shortTime } from '@/lib/time';
import type { SavedPasskey } from '@/lib/types';
import { usePasskey } from '@/lib/use-passkey';
import { withConfirm } from '@/lib/with-confirm';

const URL = '/settings/passkeys';

interface Props {
    /** The server's address, if passkeys can work there. */
    origin: string | null;
    passkeys: SavedPasskey[];
    /** The provider everyone has to log in with, if whoever runs the install wants that. */
    onlyWay?: string;
    /** Have them show that it's them, and then do this. */
    confirm: (then: () => void) => void;
}

export default function Passkeys({ origin, passkeys, onlyWay, confirm }: Props) {
    const { start, busy, error } = usePasskey<NewPasskey>(URL);
    const [failure, setFailure] = useState<string>();
    const support = passkeySupport(origin);

    function add() {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            void start({
                respond: (options, signal) =>
                    makePasskey(options, deviceName(navigator.userAgent), signal),
                onConfirm: ask,
            });
        });
    }

    function remove(id: number) {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            router.delete(`${URL}/${id}`, {
                ...inBackground,
                ...orSay(setFailure),
                onError: ask,
            });
        });
    }

    return (
        <section aria-labelledby="passkeys">
            <h2 id="passkeys" className="mb-1 text-heading3 font-medium">
                Passkeys
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                {onlyWay
                    ? `Everyone here logs in with ${onlyWay}, so a passkey only shows that it’s still you.`
                    : 'Log in with your fingerprint, face, PIN or security key. Your other ways to log in keep working.'}
            </p>
            {passkeys.length > 0 && (
                <ul className="mb-4 divide-y rounded-xl border">
                    {passkeys.map((passkey) => (
                        <li key={passkey.id} className="flex flex-wrap items-center gap-2 p-3">
                            <div className="min-w-40 flex-1">
                                <p className="text-body wrap-anywhere">{passkey.name}</p>
                                <State passkey={passkey} />
                            </div>
                            <RenamePasskey passkey={passkey} />
                            <ConfirmButton
                                label="Remove"
                                title={`Remove ${passkey.name}?`}
                                action="Remove"
                                size="sm"
                                onConfirm={() => remove(passkey.id)}
                            >
                                It won’t log you in any more. Delete it on your device too, or that
                                keeps offering it.
                            </ConfirmButton>
                        </li>
                    ))}
                </ul>
            )}
            {support === 'ready' ? (
                <Button disabled={busy} onClick={add}>
                    Add a passkey
                </Button>
            ) : (
                <p className="text-body text-muted-foreground">
                    {support === 'unnamed' &&
                        'Browsers only allow passkeys at an https address with a name, or on localhost. This server has neither, so keep using your password.'}
                    {support === 'missing' && 'This browser has no passkeys.'}
                    {support === 'elsewhere' && (
                        <>
                            Passkeys only work at the server’s own address,{' '}
                            <a
                                href={`${origin}/settings/login`}
                                className="text-link wrap-anywhere hover:underline"
                            >
                                {origin}
                            </a>
                            .
                        </>
                    )}
                </p>
            )}
            <Problem text={error ?? failure} className="mt-2" />
        </section>
    );
}

function State({ passkey }: { passkey: SavedPasskey }) {
    if (passkey.copied) {
        return (
            <p className="text-body-sm text-destructive">
                It was refused once because there may be a copy of it. If that happens again, remove
                it and add a new one.
            </p>
        );
    }

    if (passkey.elsewhere) {
        return (
            <p className="text-body-sm wrap-anywhere text-muted-foreground">
                Made for {passkey.elsewhere}, so it doesn’t work at this address.
            </p>
        );
    }

    return (
        <p className="text-body-sm text-muted-foreground">
            Added {shortDate(passkey.created_at)},{' '}
            {passkey.last_used_at ? `last used ${shortTime(passkey.last_used_at)}` : 'not used yet'}
        </p>
    );
}
