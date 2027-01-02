import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import EndField from '@/components/connections/EndField';
import GetKey from '@/components/connections/GetKey';
import RegisterApp from '@/components/connections/RegisterApp';
import { ClientFields, SecretField } from '@/components/connections/SecretFields';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { typedDay } from '@/lib/ends';
import type { Registrar } from '@/lib/registrars';
import type { Server } from '@/lib/types';

interface Props {
    server: Server;
    redirectAddress: string;
    /** The company it's from, if that only lets in registered apps. */
    registrar: Registrar | null;
    /** Whether nobody else has an account here. */
    isAlone: boolean;
    /** Where to get a new key for it. */
    keyPage?: string | null;
}

/** Replaces what a server knows its owner by. */
export default function SignInAgain(props: Props) {
    const { server, redirectAddress, registrar, isAlone, keyPage } = props;

    if (server.sign_in === 'managed') {
        return <ThroughComposio server={server} />;
    }

    if (server.sign_in !== 'oauth') {
        return <ReplaceSecret server={server} keyPage={keyPage} />;
    }

    if (registrar && !registrar.ready) {
        return <SetUp registrar={registrar} redirectAddress={redirectAddress} isAlone={isAlone} />;
    }

    return <SignIn {...props} />;
}

function ThroughComposio({ server }: { server: Server }) {
    const { post, processing, errors } = useForm({ address: '' });

    return (
        <div className="space-y-3">
            <Button
                variant={server.needs_sign_in ? 'default' : 'outline'}
                disabled={processing}
                onClick={() =>
                    post(`/settings/connections/${server.id}/sign-in`, { preserveScroll: true })
                }
            >
                Sign in again
            </Button>
            <Problem text={errors.address} />
        </div>
    );
}

function SetUp(props: { registrar: Registrar; redirectAddress: string; isAlone: boolean }) {
    const [open, setOpen] = useState(false);

    return open ? (
        <section aria-label="Set up signing in" className="w-full rounded-xl border p-4">
            <RegisterApp {...props} onCancel={() => setOpen(false)} />
        </section>
    ) : (
        <Button onClick={() => setOpen(true)}>Set up signing in</Button>
    );
}

function SignIn({ server, redirectAddress, registrar }: Props) {
    const { data, setData, post, processing, errors } = useForm({
        address: '',
        secret: '',
        client_id: '',
        client_secret: '',
    });
    const [ownApp, setOwnApp] = useState(false);
    const withApp = !registrar && (ownApp || errors.client_id !== undefined);
    const problem = errors.address ?? errors.secret ?? (registrar ? errors.client_id : undefined);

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
                {!withApp && !registrar && (
                    <Button type="button" variant="ghost" onClick={() => setOwnApp(true)}>
                        Use my own app
                    </Button>
                )}
            </div>
            <Problem text={problem} />
        </form>
    );
}

function ReplaceSecret({ server, keyPage }: Pick<Props, 'server' | 'keyPage'>) {
    const typed = typedDay(server.end);
    const [open, setOpen] = useState(false);
    const { data, setData, post, reset, processing, errors } = useForm({
        address: '',
        secret: '',
        expires_on: typed,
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
        <form onSubmit={submit} className="order-last w-full space-y-4 rounded-xl border p-4">
            <SecretField
                label={token ? 'Token' : (server.header_name ?? 'Value')}
                saved={!server.needs_sign_in}
                hint={
                    server.on_computers
                        ? 'Stored encrypted. It’s sent to this server, and to your nanos’ computers for git and gh.'
                        : 'Stored encrypted and only sent to this server.'
                }
                value={data.secret}
                error={errors.secret ?? errors.address}
                required={server.needs_sign_in}
                onChange={(value) =>
                    setData((fields) => ({
                        ...fields,
                        secret: value,
                        // The day of the old one says nothing about a new one...
                        expires_on: fields.expires_on === typed ? '' : fields.expires_on,
                    }))
                }
            />
            {keyPage && <GetKey page={keyPage} />}
            <EndField
                value={data.expires_on}
                error={errors.expires_on}
                onChange={(value) => setData('expires_on', value)}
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
