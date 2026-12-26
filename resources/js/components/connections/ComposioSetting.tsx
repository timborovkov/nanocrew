import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import OutLink from '@/components/messaging/OutLink';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import type { Composio } from '@/lib/composio';

interface Props {
    composio: Composio;
    /** Once it wasn't on and now is. */
    onTurnedOn: () => void;
}

/** Turns Composio on and off for this server, for whoever runs it. */
export default function ComposioSetting({ composio, onTurnedOn }: Props) {
    const [open, setOpen] = useState(false);

    function saved() {
        setOpen(false);

        if (!composio.on) {
            onTurnedOn();
        }
    }

    if (open) {
        return <KeyForm composio={composio} onSaved={saved} onClose={() => setOpen(false)} />;
    }

    return (
        <div className="flex flex-wrap gap-2">
            <Button variant="outline" onClick={() => setOpen(true)}>
                {composio.on ? 'Change the key or who may use it' : 'Turn on'}
            </Button>
            {composio.on && <TurnOff connections={composio.connections} />}
        </div>
    );
}

interface KeyFormProps {
    composio: Composio;
    onSaved: () => void;
    onClose: () => void;
}

function KeyForm({ composio, onSaved, onClose }: KeyFormProps) {
    const { data, setData, transform, put, processing, errors } = useForm({
        key: '',
        shared: composio.shared,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        transform((form) => ({ ...form, key: form.key || null }));
        put('/settings/composio', { preserveScroll: true, onSuccess: onSaved });
    }

    return (
        <form onSubmit={save} className="space-y-4 rounded-xl border p-4">
            <ol className="list-decimal space-y-2 pl-5 text-body">
                <li>
                    <OutLink to="https://dashboard.composio.dev/~/project/settings/api-keys">
                        Open your project’s API keys at Composio
                    </OutLink>
                    . If you’re new there, make an account first.
                </li>
                <li>
                    Copy the key that starts with <Start of="ak_" />. If you land on Composio
                    Connect, switch to Platform and open Settings, then API Keys.
                </li>
                <li>Paste it here.</li>
            </ol>
            <p className="text-body-sm text-muted-foreground">
                The key under Connect, which starts with <Start of="ck_" />, doesn’t work here. It’s
                only for your own apps, and Nanocrew makes a separate sign-in for each connection.
            </p>
            <p className="text-body-sm text-muted-foreground">
                Composio charges your account for what your nanos do, once it’s over what’s free.
                {composio.on && ' With a key from another project, everyone has to sign in again.'}
            </p>
            <SecretField
                label="Project API key"
                hint="Stored encrypted. You can’t see it again."
                saved={composio.on}
                placeholder="ak_…"
                value={data.key}
                error={errors.key}
                required={!composio.on}
                onChange={(key) => setData('key', key)}
            />
            <SwitchField
                label="Other people on this server may use it too"
                hint="They sign in with their own accounts, and what they use counts towards your plan."
                checked={data.shared}
                onChange={(shared) => setData('shared', shared)}
            />
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Checking' : 'Save'}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}

function Start({ of }: { of: string }) {
    return <code className="font-mono text-body-sm">{of}</code>;
}

function TurnOff({ connections }: { connections: number }) {
    return (
        <ConfirmButton
            label="Turn off"
            title="Turn off Composio?"
            action="Turn off"
            onConfirm={() => router.delete('/settings/composio', { preserveScroll: true })}
        >
            {connections > 0 &&
                `${connections === 1 ? '1 connection stops' : `${connections} connections stop`} working, and Composio is told to end the sign-in and forget it. `}
            The key is deleted here. To stop it from working anywhere, also delete it at Composio.
        </ConfirmButton>
    );
}
