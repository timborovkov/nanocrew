import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import { ClientFields, SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import { SIGN_INS } from '@/lib/connections';
import type { Access, Preset } from '@/lib/connections';

interface Props {
    preset: Preset;
    redirectAddress: string;
    /** Who gets it, unless they pick others. */
    access: Access;
    onClose: () => void;
}

/** Connects a server. */
export default function ServerForm({ preset, redirectAddress, access, onClose }: Props) {
    const custom = preset.id === 'custom';
    const [onlyRead, setOnlyRead] = useState(true);
    const form = useServerForm(preset, access);
    const oauth = form.data.sign_in === 'oauth';

    function submit(event: FormEvent) {
        event.preventDefault();

        form.transform(({ all_nanos, nano_ids, ...fields }) => ({
            ...fields,
            nano_ids: all_nanos ? null : nano_ids,
            address: onlyRead && preset.readOnly ? preset.readOnly : fields.address,
        }));
        form.post('/settings/connections', { preserveScroll: true });
    }

    return (
        <form onSubmit={submit} className="space-y-4 rounded-xl border p-4">
            <h3 className="text-body font-medium">
                {custom ? 'Connect a server' : `Connect ${preset.name}`}
            </h3>
            {/* The names of well-known ones only matter for a second account... */}
            {(custom || form.errors.name || form.data.name !== preset.name) && (
                <NameField form={form} />
            )}
            {custom && <CustomFields form={form} />}
            {oauth ? (
                <OwnPage form={form} name={preset.name} redirectAddress={redirectAddress} />
            ) : (
                <Secret form={form} />
            )}
            {preset.tokenPage && <TokenPage page={preset.tokenPage} />}
            {preset.readOnly && (
                <Label className="items-start gap-3 text-body font-normal">
                    <Checkbox checked={onlyRead} onCheckedChange={setOnlyRead} />
                    <span>
                        Only read
                        <span className="block text-body-sm text-muted-foreground">
                            Turn this off to also get the tools that change things.
                        </span>
                    </span>
                </Label>
            )}
            <fieldset className="space-y-2">
                <legend className="text-body font-medium text-muted-foreground">
                    Who may use it
                </legend>
                <NanoChoice
                    access={form.data}
                    onChange={(chosen) => form.setData((fields) => ({ ...fields, ...chosen }))}
                />
            </fieldset>
            {!custom && <Problem text={form.errors.address ?? form.errors.sign_in} />}
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing}>
                    {submitLabel(form.processing, oauth)}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}

function useServerForm(preset: Preset, access: Access) {
    return useForm({
        name: preset.name,
        address: preset.address,
        sign_in: preset.signIn,
        header_name: '',
        secret: '',
        client_id: '',
        client_secret: '',
        ...access,
    });
}

type ServerFormState = ReturnType<typeof useServerForm>;

function submitLabel(connecting: boolean, oauth: boolean): string {
    if (connecting) {
        return 'Connecting';
    }

    return oauth ? 'Continue' : 'Connect';
}

function NameField({ form: { data, setData, errors } }: { form: ServerFormState }) {
    return (
        <Field label="Name" error={errors.name}>
            {(control) => (
                <Input
                    {...control}
                    value={data.name}
                    autoComplete="off"
                    maxLength={60}
                    required
                    onChange={(event) => setData('name', event.target.value)}
                />
            )}
        </Field>
    );
}

function CustomFields({ form: { data, setData, errors } }: { form: ServerFormState }) {
    return (
        <>
            <Field
                label="Address"
                hint="The server’s MCP address. It usually ends in /mcp."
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
            <Field label="How to sign in" error={errors.sign_in}>
                {(control) => (
                    <Select
                        value={data.sign_in}
                        items={SIGN_INS}
                        onValueChange={(value) => value && setData('sign_in', value)}
                    >
                        <SelectTrigger {...control} className="w-full">
                            <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                            {Object.entries(SIGN_INS).map(([value, label]) => (
                                <SelectItem key={value} value={value}>
                                    {label}
                                </SelectItem>
                            ))}
                        </SelectContent>
                    </Select>
                )}
            </Field>
        </>
    );
}

/** The token or header, for a server that wants one. */
function Secret({ form: { data, setData, errors } }: { form: ServerFormState }) {
    if (data.sign_in === 'none') {
        return null;
    }

    const header = data.sign_in === 'header';

    return (
        <>
            {header && (
                <Field label="Header name" error={errors.header_name}>
                    {(control) => (
                        <Input
                            {...control}
                            value={data.header_name}
                            autoComplete="off"
                            spellCheck={false}
                            placeholder="X-Api-Key"
                            maxLength={100}
                            required
                            onChange={(event) => setData('header_name', event.target.value)}
                        />
                    )}
                </Field>
            )}
            <SecretField
                label={header ? 'Header value' : 'Token'}
                hint="Stored encrypted and only sent to this server. You can replace it, but not see it again."
                value={data.secret}
                error={errors.secret}
                onChange={(value) => setData('secret', value)}
            />
        </>
    );
}

interface OwnPageProps {
    form: ServerFormState;
    name: string;
    redirectAddress: string;
}

function OwnPage({ form: { data, setData, errors }, name, redirectAddress }: OwnPageProps) {
    const [ownApp, setOwnApp] = useState(false);

    return (
        <>
            <p className="text-body-sm text-muted-foreground">
                You’ll sign in on {name ? `${name}’s` : 'the server’s'} own page and then come back
                here.
            </p>
            {ownApp || errors.client_id ? (
                <ClientFields
                    redirectAddress={redirectAddress}
                    clientId={data.client_id}
                    clientSecret={data.client_secret}
                    error={errors.client_id}
                    secretError={errors.client_secret}
                    onClientId={(value) => setData('client_id', value)}
                    onClientSecret={(value) => setData('client_secret', value)}
                />
            ) : (
                <Button type="button" variant="outline" size="sm" onClick={() => setOwnApp(true)}>
                    Use my own app
                </Button>
            )}
        </>
    );
}

function Problem({ text }: { text: string | undefined }) {
    return (
        text && (
            <p role="alert" className="text-body-sm text-destructive">
                {text}
            </p>
        )
    );
}

function TokenPage({ page }: { page: string }) {
    return (
        <p className="text-body-sm text-muted-foreground">
            Get a token from{' '}
            <a
                href={`https://${page}`}
                target="_blank"
                rel="noreferrer"
                className="underline underline-offset-4 break-words hover:text-foreground"
            >
                {page}
            </a>
            . Give it access to only what your nanos need.
        </p>
    );
}
