import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { CLAUDE_CREDITS_GUIDE, PROVIDERS } from '@/lib/providers';
import type { Connection, Provider } from '@/lib/types';
import { takeFocus } from '@/lib/focus';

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
    const keepsKey = Boolean(connection?.has_key) && !moved;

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
        <form
            ref={takeFocus}
            tabIndex={-1}
            aria-labelledby="connection"
            onSubmit={submit}
            className="space-y-4 rounded-xl border p-4 outline-none"
        >
            <h3 id="connection" className="text-body font-medium">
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
            <SecretField
                label={custom && !keepsKey ? 'API key (if it needs one)' : 'API key'}
                hint={
                    connection?.has_key && moved
                        ? 'A saved key only works with its own address. Enter one for the new address.'
                        : 'Stored encrypted. You can replace it, but not see it again.'
                }
                saved={keepsKey}
                value={data.key}
                error={errors.key}
                placeholder={placeholder}
                maxLength={500}
                required={!custom}
                onChange={(key) => setData('key', key)}
            />
            {keyPage && (
                <p className="text-body-sm text-muted-foreground">
                    Get a key from{' '}
                    <a
                        href={`https://${keyPage}`}
                        target="_blank"
                        rel="noreferrer"
                        className="text-link hover:underline"
                    >
                        {keyPage}
                    </a>
                    .
                </p>
            )}
            {provider === 'anthropic' && (
                <p className="text-body-sm text-muted-foreground">
                    On a Claude Max, Ultra or Team plan? It includes API credits each month that
                    your nanos can use.{' '}
                    <a
                        href={CLAUDE_CREDITS_GUIDE}
                        target="_blank"
                        rel="noreferrer"
                        className="text-link hover:underline"
                    >
                        How to use them
                    </a>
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
