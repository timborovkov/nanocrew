import { router, useHttp } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import CopyButton from '@/components/chat/CopyButton';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { inBackground, NOT_SAVED, orSay } from '@/lib/saves';
import { shortDate } from '@/lib/time';
import type { OpenInvite, Space } from '@/lib/types';

interface Props {
    space: Space;
    invites: OpenInvite[];
    /** Whether the server has a mail service. */
    canSend: boolean;
}

interface Made {
    id: number;
    link: string;
    sent: boolean;
}

/** Links that let someone in. A link only comes back from the request that makes it. */
export default function Invites({ space, invites, canSend }: Props) {
    const { data, setData, transform, post, processing, errors, response, reset } = useHttp<
        { email: string },
        Made
    >({ email: '' });
    const [failure, setFailure] = useState<string>();
    // Once the new one is in the list, it's gone from there when it's used or cancelled...
    const [listed, setListed] = useState<number>();
    const isOpen = response?.id !== listed || invites.some(({ id }) => id === response?.id);

    function make(event: FormEvent) {
        event.preventDefault();
        setFailure(undefined);
        transform(({ email }) => ({ email: email || null }));
        post(`/spaces/${space.id}/invites`, {
            onSuccess: ({ id }) => {
                reset();
                router.reload({ only: ['invites'], onSuccess: () => setListed(id) });
            },
            onNetworkError: () => setFailure(NOT_SAVED),
            onHttpException: () => setFailure(NOT_SAVED),
        }).catch(() => undefined);
    }

    function cancel(id: number) {
        router.delete(`/invites/${id}`, {
            ...inBackground,
            ...orSay(setFailure),
            onStart: () => setFailure(undefined),
        });
    }

    return (
        <section aria-labelledby="invites" className="space-y-3">
            <div className="space-y-1">
                <h3 id="invites" className="text-body font-medium">
                    Invites
                </h3>
                <p className="text-body-sm text-muted-foreground">
                    A link lets one person in, for seven days. They can make an account with it,
                    also when sign-up is closed.
                </p>
                <p className="text-body-sm text-muted-foreground">
                    Whoever joins can read every chat here, from the start. That includes what nanos
                    wrote from your connections, such as your email.
                </p>
                <p className="text-body-sm text-muted-foreground">
                    They can also open the nanos’ files, and use whatever the nanos’ browsers and
                    tools, such as the GitHub CLI, are signed in to. That includes what you signed
                    in to before.
                </p>
            </div>
            <form onSubmit={make} className="space-y-3">
                {canSend && (
                    <Field
                        label="Email"
                        hint="Leave it empty to only get a link."
                        error={errors.email}
                    >
                        {(control) => (
                            <Input
                                {...control}
                                type="email"
                                value={data.email}
                                autoComplete="off"
                                onChange={(event) => setData('email', event.target.value)}
                            />
                        )}
                    </Field>
                )}
                <Button type="submit" variant="secondary" size="sm" disabled={processing}>
                    {data.email ? 'Send invite' : 'Create link'}
                </Button>
                {!canSend && errors.email && (
                    <p role="alert" className="text-body-sm text-destructive">
                        {errors.email}
                    </p>
                )}
            </form>
            {response && isOpen && (
                <div className="space-y-1.5 rounded-xl border bg-card p-3">
                    <div className="flex items-center gap-1">
                        <code className="min-w-0 flex-1 rounded-md bg-muted px-2 py-1.5 font-mono text-label break-all">
                            {response.link}
                        </code>
                        <CopyButton label="Copy invite link" read={() => response.link} />
                    </div>
                    <p role="status" className="text-body-sm text-warning">
                        {response.sent && 'It’s on its way by email too. '}
                        Copy it now. You can’t see the link again.
                    </p>
                </div>
            )}
            {failure && (
                <p role="alert" className="text-body-sm text-destructive">
                    {failure}
                </p>
            )}
            {invites.length > 0 && (
                <ul className="divide-y rounded-xl border bg-card">
                    {invites.map((invite) => (
                        <li key={invite.id} className="flex items-center gap-2 px-3 py-2">
                            <div className="min-w-0 flex-1">
                                <p className="truncate text-body">
                                    {invite.email ?? `Link from ${shortDate(invite.created_at)}`}
                                </p>
                                <p className="truncate text-body-sm text-muted-foreground">
                                    By {invite.inviter}, until {shortDate(invite.expires_at)}
                                </p>
                            </div>
                            <Button
                                variant="ghost"
                                size="sm"
                                aria-label={`Cancel ${invite.email ? `the invite for ${invite.email}` : `the link from ${shortDate(invite.created_at)}`}`}
                                onClick={() => cancel(invite.id)}
                            >
                                Cancel
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
