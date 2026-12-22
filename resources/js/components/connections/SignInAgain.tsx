import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import { ClientFields, SecretField } from '@/components/connections/SecretFields';
import { Button } from '@/components/ui/button';
import type { Server } from '@/lib/types';

interface Props {
    server: Server;
    redirectAddress: string;
}

/** Replaces what a server knows its owner by. */
export default function SignInAgain({ server, redirectAddress }: Props) {
    return server.sign_in === 'oauth' ? (
        <SignIn server={server} redirectAddress={redirectAddress} />
    ) : (
        <ReplaceSecret server={server} />
    );
}

function SignIn({ server, redirectAddress }: Props) {
    const { data, setData, post, processing, errors } = useForm({
        address: '',
        secret: '',
        client_id: '',
        client_secret: '',
    });
    const [ownApp, setOwnApp] = useState(false);
    const withApp = ownApp || errors.client_id !== undefined;
    const problem = errors.address ?? errors.secret;

    function submit(event: FormEvent) {
        event.preventDefault();
        post(`/settings/connections/${server.id}/sign-in`, { preserveScroll: true });
    }

    return (
        <form onSubmit={submit} className={withApp ? 'w-full space-y-3' : 'space-y-3'}>
            {withApp && (
                <ClientFields
                    redirectAddress={redirectAddress}
                    clientId={data.client_id}
                    clientSecret={data.client_secret}
                    error={errors.client_id}
                    secretError={errors.client_secret}
                    onClientId={(value) => setData('client_id', value)}
                    onClientSecret={(value) => setData('client_secret', value)}
                />
            )}
            <div className="flex flex-wrap gap-2">
                <Button
                    type="submit"
                    variant={server.needs_sign_in ? 'default' : 'outline'}
                    disabled={processing}
                >
                    Sign in again
                </Button>
                {!withApp && (
                    <Button type="button" variant="ghost" onClick={() => setOwnApp(true)}>
                        Use my own app
                    </Button>
                )}
            </div>
            {problem && (
                <p role="alert" className="text-body-sm text-destructive">
                    {problem}
                </p>
            )}
        </form>
    );
}

function ReplaceSecret({ server }: { server: Server }) {
    const [open, setOpen] = useState(false);
    const { data, setData, post, reset, processing, errors } = useForm({
        address: '',
        secret: '',
    });
    const token = server.sign_in === 'token';

    function submit(event: FormEvent) {
        event.preventDefault();
        post(`/settings/connections/${server.id}/sign-in`, {
            preserveScroll: true,
            onSuccess: () => {
                reset();
                setOpen(false);
            },
        });
    }

    if (!open) {
        return (
            <Button
                variant={server.needs_sign_in ? 'default' : 'outline'}
                onClick={() => setOpen(true)}
            >
                Replace {token ? 'token' : 'value'}
            </Button>
        );
    }

    return (
        <form onSubmit={submit} className="w-full space-y-4 rounded-xl border p-4">
            <SecretField
                label={token ? 'New token' : `New ${server.header_name ?? 'value'}`}
                hint="Stored encrypted and only sent to this server."
                value={data.secret}
                error={errors.secret ?? errors.address}
                onChange={(value) => setData('secret', value)}
            />
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Checking' : 'Save'}
                </Button>
                <Button type="button" variant="ghost" onClick={() => setOpen(false)}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}
