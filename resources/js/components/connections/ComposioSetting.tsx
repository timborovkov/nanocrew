import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import type { Composio } from '@/lib/composio';

/** Turns Composio on and off for this server, for whoever runs it. */
export default function ComposioSetting({ composio }: { composio: Composio }) {
    const [open, setOpen] = useState(false);

    if (open) {
        return <KeyForm composio={composio} onClose={() => setOpen(false)} />;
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

function KeyForm({ composio, onClose }: { composio: Composio; onClose: () => void }) {
    const { data, setData, transform, put, processing, errors } = useForm({
        key: '',
        shared: composio.shared,
    });

    function save(event: FormEvent) {
        event.preventDefault();
        transform((form) => ({ ...form, key: form.key || null }));
        put('/settings/composio', { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={save} className="space-y-4 rounded-xl border p-4">
            <p className="text-body-sm text-muted-foreground">
                Make an account and a project at{' '}
                <a
                    href="https://composio.dev"
                    target="_blank"
                    rel="noreferrer"
                    className="text-link hover:underline"
                >
                    composio.dev
                </a>
                , and copy the project’s API key. Composio charges that account for what your nanos
                do, once it’s over what’s free.
            </p>
            <SecretField
                label={composio.on ? 'New API key' : 'API key'}
                hint={
                    composio.on
                        ? 'Leave it empty to keep the one that’s saved. With a key from another project, everyone has to sign in again.'
                        : 'Stored encrypted. You can’t see it again.'
                }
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
