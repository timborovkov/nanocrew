import { Form, router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import AuthPage from '@/components/AuthPage';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/spinner';
import type { GuestRole } from '@/lib/guests';
import { tokenIn } from '@/lib/invites';
import { reveal } from '@/lib/reveal';
import { useTheme } from '@/lib/theme';

interface Offer {
    title: string;
    inviter: string;
    /** The guest who sent the link, if one did. */
    guest: string | null;
    role: GuestRole;
}

/** What someone did that brought them here without a link. */
const GONE: Partial<Record<string, { title: string; text: string }>> = {
    leaving: {
        title: 'You left',
        text: 'This browser can’t open it any more. To come back, you need a link that still works.',
    },
    deleting: { title: 'It’s deleted', text: 'Nobody can open it any more.' },
};

/**
 * Where a link for guests goes. Its token is in the part of the address that browsers keep to themselves, so the
 * page sends it.
 */
export default function Join({ pageId, offer }: { pageId: number; offer: Offer | null }) {
    const [state, setState] = useState<'opening' | 'opened' | 'failed'>(() =>
        tokenIn(window.location.hash) ? 'opening' : 'opened',
    );

    useTheme();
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
                `/guest/${pageId}/join`,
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
    }, [pageId]);

    if (state === 'opening') {
        return (
            <AuthPage title="Opening your link">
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

    if (!offer) {
        const gone = GONE[new URLSearchParams(window.location.search).get('after') ?? ''];

        if (gone) {
            return (
                <AuthPage title={gone.title}>
                    <p className="text-body text-muted-foreground">{gone.text}</p>
                </AuthPage>
            );
        }

        return (
            <AuthPage title="This link doesn’t work">
                <p className="text-body text-muted-foreground">
                    It was used, ended or is too old. Ask whoever sent it for a new one.
                </p>
            </AuthPage>
        );
    }

    return <Offered pageId={pageId} offer={offer} />;
}

function Offered({ pageId, offer }: { pageId: number; offer: Offer }) {
    const sender = offer.guest === null ? offer.inviter : reveal(offer.guest);

    return (
        <AuthPage title={reveal(offer.title)}>
            <p className="text-body break-words text-muted-foreground">
                {sender} shared this with you
                {offer.guest !== null && `, as a guest of ${offer.inviter}`}. You don’t need an
                account. This browser stays signed in to it. {offer.inviter}
                {offer.guest !== null && ` and ${sender}`} {offer.guest === null ? 'sees' : 'see'}{' '}
                the name you choose, and it’s beside anything you say about this.
            </p>
            <Form action={`/guest/${pageId}`} method="post" className="space-y-5">
                {({ errors, processing }) => (
                    <>
                        <Field label="Your name" error={errors.name}>
                            {(control) => (
                                <Input
                                    {...control}
                                    name="name"
                                    size="lg"
                                    autoComplete="name"
                                    maxLength={60}
                                    required
                                />
                            )}
                        </Field>
                        <Button type="submit" size="lg" disabled={processing} className="w-full">
                            Open it
                        </Button>
                    </>
                )}
            </Form>
        </AuthPage>
    );
}
