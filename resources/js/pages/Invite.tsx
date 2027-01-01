import { Form, Link, router, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import AccountFields from '@/components/AccountFields';
import AuthPage from '@/components/AuthPage';
import SsoLogin from '@/components/login/SsoLogin';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { tokenIn } from '@/lib/invites';
import { shortDate } from '@/lib/time';
import type { SharedProps, SsoOffer } from '@/lib/types';

interface Offer {
    space: string;
    inviter: string;
    expires_at: string;
}

/**
 * Where an invite link goes. Its token is in the part of the address that browsers keep to
 * themselves, so the page sends it.
 */
export default function Invite({ offer, sso }: { offer: Offer | null; sso: SsoOffer | null }) {
    const [state, setState] = useState<'opening' | 'opened' | 'failed'>(() =>
        tokenIn(window.location.hash) ? 'opening' : 'opened',
    );

    useEffect(() => {
        function open() {
            const token = tokenIn(window.location.hash);

            if (!token) {
                return;
            }

            const fail = () => {
                setState('failed');

                return false;
            };

            setState('opening');
            router.post(
                '/invite',
                { token },
                {
                    replace: true,
                    onSuccess: () => setState('opened'),
                    onError: () => setState('opened'),
                    onNetworkError: fail,
                    onHttpException: fail,
                },
            );
        }

        open();
        // Another link in the same tab only changes this part...
        window.addEventListener('hashchange', open);

        return () => window.removeEventListener('hashchange', open);
    }, []);

    if (state === 'opening') {
        return (
            <AuthPage title="Opening your invite">
                <Spinner aria-label="Loading" />
            </AuthPage>
        );
    }

    if (state === 'failed') {
        return (
            <AuthPage title="That didn’t load">
                <p role="alert" className="text-body text-muted-foreground">
                    Wait a minute, then open the link again.
                </p>
            </AuthPage>
        );
    }

    return offer ? <Offered offer={offer} sso={sso} /> : <Gone />;
}

function Gone() {
    return (
        <AuthPage title="This invite doesn’t work">
            <p className="text-body text-muted-foreground">
                It was used, cancelled or is too old. Ask whoever sent it for a new one.
            </p>
            <Link
                href="/"
                className="inline-block text-body underline underline-offset-4 pointer-coarse:py-2.5"
            >
                Go to Nanocrew
            </Link>
        </AuthPage>
    );
}

function Offered({ offer, sso }: { offer: Offer; sso: SsoOffer | null }) {
    const { userName } = usePage<SharedProps>().props;

    return (
        <AuthPage title={`Join ${offer.space}`}>
            <div className="space-y-3 text-body text-muted-foreground">
                <p className="break-words">
                    {offer.inviter} invited you to share this space and its nanos. The invite works
                    until {shortDate(offer.expires_at)}.
                </p>
                <ul className="list-disc space-y-1.5 pl-5">
                    <li>
                        Everyone in the space sees what’s in its chats, with the commands its nanos
                        run and what those return. They can use its nanos and open their files.
                    </li>
                    <li>
                        They can also use whatever the nanos’ browsers and tools are signed in to,
                        including what you sign in to there.
                    </li>
                    <li>What you write or upload there may go to other members’ AI providers.</li>
                    <li>
                        Your keys, connections and approvals stay yours. But everyone reads what a
                        nano writes, also when it got that from your connections.
                    </li>
                </ul>
            </div>
            {userName === null ? <NewAccount sso={sso} /> : <Join userName={userName} />}
        </AuthPage>
    );
}

function Join({ userName }: { userName: string }) {
    const [joining, setJoining] = useState(false);

    return (
        <div className="space-y-5">
            <Button
                size="lg"
                disabled={joining}
                className="w-full"
                onClick={() =>
                    router.post(
                        '/invite/join',
                        {},
                        {
                            onStart: () => setJoining(true),
                            onFinish: () => setJoining(false),
                        },
                    )
                }
            >
                Join as {userName}
            </Button>
            <Link
                href="/"
                className="block text-body underline underline-offset-4 pointer-coarse:py-2.5"
            >
                Not now
            </Link>
        </div>
    );
}

function NewAccount({ sso }: { sso: SsoOffer | null }) {
    return (
        <>
            {sso && (
                <SsoLogin
                    label={`Join with ${sso.name}`}
                    variant={sso.required ? 'default' : 'secondary'}
                />
            )}
            {!sso?.required && (
                <Form action="/invite/account" method="post" className="space-y-5">
                    {({ errors, processing }) => (
                        <>
                            <AccountFields errors={errors} />
                            <Button
                                type="submit"
                                size="lg"
                                disabled={processing}
                                className="w-full"
                            >
                                Create account and join
                            </Button>
                        </>
                    )}
                </Form>
            )}
            <p className="text-body text-muted-foreground">
                Already signed up?{' '}
                <Link href="/login" className="text-foreground underline underline-offset-4">
                    Log in to join
                </Link>
            </p>
        </>
    );
}
