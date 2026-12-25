import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import { deviceName } from '@/lib/push';
import { inBackground, orSay } from '@/lib/saves';
import { shortDate, shortTime } from '@/lib/time';
import type { LoggedInDevice } from '@/lib/types';
import { withConfirm } from '@/lib/with-confirm';

interface Props {
    devices: LoggedInDevice[];
    /** The one this page is open in. */
    current: number | null;
    /** Have them show that it's them, and then do this. */
    confirm: (then: () => void) => void;
}

export default function Devices({ devices, current, confirm }: Props) {
    const [failure, setFailure] = useState<string>();

    function endOthers() {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            router.delete('/settings/login/devices', {
                ...inBackground,
                ...orSay(setFailure),
                onError: ask,
            });
        });
    }

    return (
        <section aria-labelledby="devices">
            <h2 id="devices" className="mb-1 text-heading3 font-medium">
                Where you’re logged in
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                If you don’t know one of these, log out everywhere else.
            </p>
            <ul className="mb-4 divide-y rounded-xl border">
                {devices.map((device) => (
                    <li key={device.id} className="p-3">
                        <p className="text-body wrap-anywhere">
                            {deviceName(device.user_agent)}
                            {device.id === current && (
                                <span className="text-muted-foreground"> (this browser)</span>
                            )}
                        </p>
                        <p className="text-body-sm text-muted-foreground">
                            Since {shortDate(device.created_at)}, last seen{' '}
                            {shortTime(device.last_seen_at)}
                        </p>
                    </li>
                ))}
            </ul>
            <ConfirmButton
                label="Log out everywhere else"
                title="Log out everywhere else?"
                action="Log out"
                onConfirm={endOthers}
            >
                You stay logged in here. Everywhere else, you have to log in again. A linked
                Telegram account stays linked, and open invites still let someone in. Look at them
                under{' '}
                <Link href="/settings/messaging" className="text-link hover:underline">
                    Messaging
                </Link>{' '}
                and{' '}
                <Link href="/settings/space" className="text-link hover:underline">
                    Space
                </Link>
                .
            </ConfirmButton>
            <Problem text={failure} className="mt-2" />
        </section>
    );
}
