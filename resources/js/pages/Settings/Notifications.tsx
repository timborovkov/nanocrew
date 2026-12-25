import { Head, Link, router } from '@inertiajs/react';
import { useState } from 'react';

import InstallApp from '@/components/InstallApp';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { pushSupport, subscribe, unsubscribe } from '@/lib/push';
import type { Support } from '@/lib/push';
import { ifOffline, inBackground, inTurn } from '@/lib/saves';

const DEVICES_URL = '/settings/notifications/devices';
const FAILED = 'This browser couldn’t turn them on. Try again, or use another browser.';

const PROBLEMS: Record<Exclude<Support, 'ready'>, string> = {
    denied: 'Notifications are blocked for this site. Allow them in your browser’s settings, then reload this page.',
    insecure: 'Browsers only allow notifications over HTTPS or on localhost.',
    install:
        'An iPhone or iPad only allows notifications from an app on its Home Screen. Add Nanocrew there, open it, and turn them on here.',
    missing: 'This browser can’t show notifications from a website.',
};

interface Device {
    id: number;
    device: string;
}

interface Props {
    /** What browsers check that a notification comes from here. */
    pushKey: string;
    pushDevices: Device[];
    /** The one this page is open in, if it gets notifications. */
    thisDevice: number | null;
    privateNotifications: boolean;
}

export default function Notifications(props: Props) {
    return (
        <div className="space-y-8">
            <Head title="Notifications" />
            <Devices {...props} />
            <Privacy isPrivate={props.privateNotifications} />
        </div>
    );
}

function Devices({ pushKey, pushDevices, thisDevice }: Props) {
    const [error, setError] = useState<string>();
    const [busy, setBusy] = useState(false);
    const support = pushSupport();

    async function turnOn() {
        setError(undefined);
        setBusy(true);

        try {
            const browser = await subscribe(pushKey);

            if (!browser) {
                setBusy(false);
                setError('You didn’t allow notifications, so they stay off.');

                return;
            }

            router.post(DEVICES_URL, browser, {
                ...inBackground,
                ...ifOffline(setError),
                onError: (errors) => setError(errors.endpoint ?? FAILED),
                onFinish: () => setBusy(false),
            });
        } catch {
            setBusy(false);
            setError(FAILED);
        }
    }

    function remove(id: number) {
        setError(undefined);
        router.delete(`${DEVICES_URL}/${id}`, {
            ...inBackground,
            ...ifOffline(setError),
            onSuccess: () => {
                if (id === thisDevice) {
                    // The server forgot it already, so this only tidies up...
                    unsubscribe().catch(() => undefined);
                }
            },
        });
    }

    return (
        <section aria-labelledby="notifications">
            <h2 id="notifications" className="mb-1 text-heading3 font-medium">
                Notifications
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Hear when a nano needs an answer, finishes something that took a minute or more, or
                a routine reports. Each nano’s profile says how much you hear from it. For Telegram,
                look in{' '}
                <Link href="/settings/messaging" className="text-link hover:underline">
                    Messaging
                </Link>
                .
            </p>
            {pushDevices.length > 0 && (
                <ul className="mb-4 divide-y rounded-xl border">
                    {pushDevices.map(({ id, device }) => (
                        <li key={id} className="flex items-center gap-3 p-3 text-body">
                            <span className="min-w-0 flex-1 wrap-anywhere">
                                {device}
                                {id === thisDevice && (
                                    <span className="text-muted-foreground"> (this browser)</span>
                                )}
                            </span>
                            <Button
                                variant="secondary"
                                size="sm"
                                aria-label={`Turn off for ${device}`}
                                onClick={() => remove(id)}
                            >
                                Turn off
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
            {thisDevice === null &&
                (support === 'ready' ? (
                    <Button disabled={busy} onClick={turnOn}>
                        Turn on in this browser
                    </Button>
                ) : (
                    <div className="space-y-2">
                        <p className="text-body text-muted-foreground">{PROBLEMS[support]}</p>
                        {support === 'install' && <InstallApp />}
                    </div>
                ))}
            {error && (
                <p role="alert" className="mt-2 text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </section>
    );
}

function Privacy({ isPrivate }: { isPrivate: boolean }) {
    const [error, setError] = useState<string>();

    function save(shown: boolean) {
        setError(undefined);
        inTurn((done) =>
            router.put(
                '/settings/notifications',
                { private: !shown },
                { ...inBackground, ...ifOffline(setError), onFinish: done },
            ),
        );
    }

    return (
        <section aria-labelledby="privacy">
            <h2 id="privacy" className="mb-3 text-heading3 font-medium">
                On a locked screen
            </h2>
            <SwitchField
                label="Show names and messages"
                hint="Off, a notification only says that a nano needs you or is done. On, anyone who sees your screen can read who it is and what it says. This also counts for notifications in Telegram."
                error={error}
                checked={!isPrivate}
                onChange={save}
            />
        </section>
    );
}
