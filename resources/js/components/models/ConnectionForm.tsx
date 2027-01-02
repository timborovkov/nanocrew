import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import EndField from '@/components/connections/EndField';
import GetKey from '@/components/connections/GetKey';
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
    const { name } = PROVIDERS[provider];
    const custom = provider === 'compatible';
    const { data, setData, post, put, transform, processing, errors } = useForm({
        address: connection?.address ?? '',
        key: '',
        expires_on: typedEnd(connection),
    });
    const isMoved = custom && connection && data.address.trim() !== connection.address;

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
                <AddressField
                    value={data.address}
                    error={errors.address}
                    onChange={(address) => setData('address', address)}
                />
            )}
            <KeyFields
                provider={provider}
                connection={connection}
                isMoved={isMoved}
                values={data}
                errors={errors}
                onChange={(changed) => setData((fields) => ({ ...fields, ...changed }))}
            />
            {provider === 'anthropic' && <ClaudeCredits />}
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

interface KeyValues {
    key: string;
    expires_on: string;
}

interface KeyProps {
    provider: Provider;
    connection?: Connection;
    /** Whether the address is another one than the saved key is for. */
    isMoved?: boolean;
    values: KeyValues;
    errors: Partial<Record<keyof KeyValues, string>>;
    onChange: (changed: Partial<KeyValues>) => void;
}

/** The key, where to get one, and when it ends if its provider doesn't say so. */
function KeyFields({ provider, connection, isMoved, values, errors, onChange }: KeyProps) {
    const { keyPage, placeholder } = PROVIDERS[provider];
    const custom = provider === 'compatible';
    const hasKey = Boolean(connection?.has_key);
    const keepsKey = hasKey && !isMoved && !connection?.ended;
    // OpenRouter says it itself, and a server of their own may have no key...
    const canEnd = provider !== 'open_router' && (!custom || keepsKey || values.key !== '');

    return (
        <>
            <SecretField
                label={custom && !keepsKey ? 'API key (if it needs one)' : 'API key'}
                hint={
                    hasKey && isMoved
                        ? 'A saved key only works with its own address. Enter one for the new address.'
                        : 'Stored encrypted. You can replace it, but not see it again.'
                }
                saved={keepsKey}
                value={values.key}
                error={errors.key}
                placeholder={placeholder}
                maxLength={500}
                required={!custom && !keepsKey}
                onChange={(key) =>
                    onChange({
                        key,
                        // The day of the old one says nothing about a new one...
                        expires_on:
                            values.expires_on === typedEnd(connection) ? '' : values.expires_on,
                    })
                }
            />
            {keyPage && <GetKey page={`https://${keyPage}`} />}
            {canEnd && (
                <EndField
                    value={values.expires_on}
                    error={errors.expires_on}
                    onChange={(expires_on) => onChange({ expires_on })}
                />
            )}
        </>
    );
}

function typedEnd(connection?: Connection): string {
    return connection?.end?.typed ? connection.end.on : '';
}

interface AddressProps {
    value: string;
    error?: string;
    onChange: (address: string) => void;
}

function AddressField({ value, error, onChange }: AddressProps) {
    return (
        <Field
            label="Address"
            hint="For Ollama on this server, http://localhost:11434/v1"
            error={error}
        >
            {(control) => (
                <Input
                    {...control}
                    value={value}
                    inputMode="url"
                    autoComplete="off"
                    spellCheck={false}
                    placeholder="https://"
                    maxLength={2000}
                    required
                    onChange={(event) => onChange(event.target.value)}
                />
            )}
        </Field>
    );
}

function ClaudeCredits() {
    return (
        <p className="text-body-sm text-muted-foreground">
            On a Claude Max, Ultra or Team plan? It includes API credits each month that your nanos
            can use.{' '}
            <a
                href={CLAUDE_CREDITS_GUIDE}
                target="_blank"
                rel="noreferrer"
                className="text-link hover:underline"
            >
                How to use them
            </a>
        </p>
    );
}
