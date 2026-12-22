import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PROVIDERS } from '@/lib/providers';
import type { Connection, Provider } from '@/lib/types';

interface Props {
    provider: Provider;
    /** The one to change, or nothing to add one. */
    connection?: Connection;
    onClose: () => void;
}

/** Connects a provider, or changes the key or address of one. */
export default function ConnectionForm({ provider, connection, onClose }: Props) {
    const { name, keyPage, placeholder } = PROVIDERS[provider];
    const custom = provider === 'compatible';
    const { data, setData, post, put, transform, processing, errors } = useForm({
        address: connection?.address ?? '',
        key: '',
    });
    const moved = custom && connection && data.address.trim() !== connection.address;

    function submit(event: FormEvent) {
        event.preventDefault();

        const options = { preserveScroll: true, onSuccess: onClose };

        if (connection) {
            put(`/settings/models/${connection.id}`, options);
        } else {
            transform((fields) => ({ ...fields, provider }));
            post('/settings/models', options);
        }
    }

    return (
        <form onSubmit={submit} className="space-y-4 rounded-xl border p-4">
            <h3 className="text-body font-medium">
                {connection ? `Change ${connection.label}` : `Connect ${name}`}
            </h3>
            {custom && (
                <Field
                    label="Address"
                    hint="For Ollama on this server, http://localhost:11434/v1"
                    error={errors.address}
                >
                    {(control) => (
                        <Input
                            {...control}
                            value={data.address}
                            inputMode="url"
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="https://"
                            maxLength={2000}
                            required
                            onChange={(event) => setData('address', event.target.value)}
                        />
                    )}
                </Field>
            )}
            <Field
                label={custom ? 'API key (if it needs one)' : 'API key'}
                hint={keyHint(connection, Boolean(moved))}
                error={errors.key}
            >
                {(control) => (
                    <Input
                        {...control}
                        type="password"
                        value={data.key}
                        autoComplete="off"
                        spellCheck={false}
                        placeholder={placeholder}
                        maxLength={500}
                        required={!custom}
                        onChange={(event) => setData('key', event.target.value)}
                    />
                )}
            </Field>
            {keyPage && (
                <p className="text-body-sm text-muted-foreground">
                    Get a key from{' '}
                    <a
                        href={`https://${keyPage}`}
                        target="_blank"
                        rel="noreferrer"
                        className="underline underline-offset-4 hover:text-foreground"
                    >
                        {keyPage}
                    </a>
                    .
                </p>
            )}
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Checking' : connection ? 'Save' : 'Connect'}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}

function keyHint(connection: Connection | undefined, moved: boolean): string {
    if (moved) {
        return 'A saved key only works with its own address. Enter one for the new address.';
    }

    if (connection?.provider === 'compatible') {
        return 'Leave this empty to keep what you have.';
    }

    return 'Stored encrypted. You can replace it, but not see it again.';
}
