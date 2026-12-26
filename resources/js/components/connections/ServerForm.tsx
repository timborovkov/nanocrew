import { useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import GitHubPermissions from '@/components/connections/GitHubPermissions';
import NanoChoice from '@/components/connections/NanoChoice';
import { ClientFields } from '@/components/connections/SecretFields';
import RegisterApp from '@/components/connections/RegisterApp';
import WayInFields from '@/components/connections/WayInFields';
import Choice from '@/components/Choice';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { GIT_HINT, SIGN_IN_OPTIONS } from '@/lib/connections';
import type { Access, App, Preset } from '@/lib/connections';
import type { Registrar } from '@/lib/registrars';
import type { Pickable } from '@/lib/types';

interface Props {
    preset: Preset;
    /** The company it's from, if that only lets in registered apps. */
    registrar?: Registrar;
    redirectAddress: string;
    /** Whether nobody else has an account here. */
    isAlone: boolean;
    /** Who gets it, unless they pick others. */
    access: Access;
    /** Connects the same app through Composio, if that's on and has it. */
    onManaged?: () => void;
    onClose: () => void;
}

/** Connects a server, after registering an app for it if there has to be one. */
export default function ServerForm(props: Props) {
    const { preset, registrar, redirectAddress, isAlone, onManaged, onClose } = props;

    if (!registrar || registrar.ready) {
        return <Connect {...props} />;
    }

    return (
        <section aria-labelledby="set-up" className="space-y-4 rounded-xl border p-4">
            <h3 id="set-up" className="text-body font-medium">
                Set up {preset.name}
            </h3>
            {onManaged && (
                <Button type="button" variant="outline" onClick={onManaged}>
                    Connect through Composio instead
                </Button>
            )}
            <RegisterApp
                registrar={registrar}
                redirectAddress={redirectAddress}
                isAlone={isAlone}
                onCancel={onClose}
            />
        </section>
    );
}

function Connect({ preset, registrar, redirectAddress, access, onClose }: Props) {
    const { app } = preset;
    const [onlyRead, setOnlyRead] = useState(true);
    const form = useServerForm(preset, access);
    const oauth = form.data.sign_in === 'oauth';

    function submit(event: FormEvent) {
        event.preventDefault();

        form.transform(({ all_nanos, nano_ids, ...fields }) => ({
            ...fields,
            nano_ids: all_nanos ? null : nano_ids,
            address: onlyRead && app?.read_only ? app.read_only : fields.address,
        }));
        form.post('/settings/connections', { preserveScroll: true });
    }

    return (
        <form onSubmit={submit} className="space-y-4 rounded-xl border p-4">
            <h3 className="text-body font-medium">
                {app ? `Connect ${app.name}` : 'Connect a server'}
            </h3>
            {app && (
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    At {onlyRead && app.read_only ? app.read_only : app.address}
                </p>
            )}
            {preset.unchecked && (
                <p className="text-body-sm">
                    This one is from the public list, and Nanocrew hasn’t checked it. Only connect
                    it if you know whose address this is.
                </p>
            )}
            {/* The names of well-known ones only matter for a second account... */}
            {(!app || form.errors.name || form.data.name !== preset.name) && (
                <NameField form={form} />
            )}
            {!app && <CustomFields form={form} />}
            {oauth ? (
                <OwnPage
                    form={form}
                    app={app}
                    registrar={registrar}
                    redirectAddress={redirectAddress}
                />
            ) : (
                <WithSecret form={form} app={app} />
            )}
            {app?.read_only && <OnlyRead app={app} checked={onlyRead} onChange={setOnlyRead} />}
            <GitSwitch form={form} app={app} />
            <WhoMayUse form={form} />
            {app && <Problem text={form.errors.address ?? form.errors.sign_in} />}
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing}>
                    {submitLabel(form.processing, oauth, registrar)}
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
        header_name: preset.headerName,
        secret: '',
        client_id: '',
        client_secret: '',
        on_computers: false,
        ...access,
    });
}

type ServerFormState = ReturnType<typeof useServerForm>;

function submitLabel(connecting: boolean, oauth: boolean, registrar?: Registrar): string {
    if (connecting) {
        return 'Connecting';
    }

    if (registrar) {
        return `Sign in with ${registrar.name}`;
    }

    return oauth ? 'Continue' : 'Connect';
}

function WhoMayUse({ form: { data, setData } }: { form: ServerFormState }) {
    const { nanos } = usePage<{ nanos?: Pickable[] }>().props;

    // The welcome has nobody to choose from yet...
    if (!nanos) {
        return (
            <p className="text-body-sm text-muted-foreground">
                All your nanos may use it, also those you hire later. You can choose which ones in
                Settings, under Apps.
            </p>
        );
    }

    return (
        <fieldset>
            <legend className="mb-2 text-body font-medium">Who may use it</legend>
            <NanoChoice
                access={data}
                onChange={(chosen) => setData((fields) => ({ ...fields, ...chosen }))}
            />
        </fieldset>
    );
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
                    <Choice
                        {...control}
                        value={data.sign_in}
                        options={SIGN_IN_OPTIONS}
                        onChange={(value) => setData('sign_in', value)}
                    />
                )}
            </Field>
        </>
    );
}

interface OwnPageProps {
    form: ServerFormState;
    app?: App;
    registrar?: Registrar;
    redirectAddress: string;
}

function OwnPage({ form, app, registrar, redirectAddress }: OwnPageProps) {
    const { data, setData, errors, clearErrors } = form;
    const [ownApp, setOwnApp] = useState(false);
    const page = registrar ?? app;

    function leaveOwnApp() {
        setOwnApp(false);
        clearErrors('client_id', 'client_secret');
        setData((fields) => ({ ...fields, client_id: '', client_secret: '' }));
    }

    return (
        <>
            <p className="text-body-sm text-muted-foreground">
                You’ll sign in on {page ? `${page.name}’s` : 'the server’s'} own page and then come
                back here.
            </p>
            {registrar ? (
                <Problem text={errors.client_id} />
            ) : ownApp || errors.client_id ? (
                <>
                    <ClientFields
                        redirectAddress={redirectAddress}
                        clientId={data.client_id}
                        clientSecret={data.client_secret}
                        error={errors.client_id}
                        secretError={errors.client_secret}
                        onClientId={(value) => setData('client_id', value)}
                        onClientSecret={(value) => setData('client_secret', value)}
                    />
                    <Button type="button" variant="outline" size="sm" onClick={leaveOwnApp}>
                        Sign in without my own app
                    </Button>
                </>
            ) : (
                <div className="flex flex-wrap gap-2">
                    {app?.token_page && (
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            onClick={() => setData('sign_in', 'token')}
                        >
                            Use an API key instead
                        </Button>
                    )}
                    <Button type="button" variant="ghost" size="sm" onClick={() => setOwnApp(true)}>
                        Use my own app
                    </Button>
                </div>
            )}
        </>
    );
}

function WithSecret({ form, app }: { form: ServerFormState; app?: App }) {
    const { data, setData, errors } = form;
    // An app that people sign in to, where they chose to enter a key...
    const instead = app?.sign_in === 'oauth';

    return (
        <>
            <WayInFields
                signIn={data.sign_in}
                onComputers={data.on_computers}
                tokenLabel={instead ? 'API key' : undefined}
                header_name={data.header_name}
                secret={data.secret}
                errors={errors}
                onChange={(field, value) => setData(field, value)}
            />
            {app && <TokenHelp app={app} name={instead ? 'an API key' : 'a token'} />}
            {instead && (
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() =>
                        setData((fields) => ({ ...fields, sign_in: 'oauth', secret: '' }))
                    }
                >
                    Sign in instead
                </Button>
            )}
        </>
    );
}

interface OnlyReadProps {
    app: App;
    checked: boolean;
    onChange: (checked: boolean) => void;
}

function OnlyRead({ app, checked, onChange }: OnlyReadProps) {
    return (
        <Label className="items-start gap-3 text-body font-normal">
            <Checkbox checked={checked} onCheckedChange={onChange} />
            <span>
                Only read
                <span className="block text-body-sm text-muted-foreground">
                    Turn this off to also get the tools that change things.
                    {app.id === 'github' && ' It doesn’t limit git and gh, only the token does.'}
                </span>
            </span>
        </Label>
    );
}

function GitSwitch({ form: { data, setData }, app }: { form: ServerFormState; app?: App }) {
    return app?.id === 'github' ? (
        <SwitchField
            label="Sign in git and gh with this token too"
            hint={GIT_HINT}
            checked={data.on_computers}
            onChange={(checked) => setData('on_computers', checked)}
        />
    ) : null;
}

function TokenHelp({ app, name }: { app: App; name: string }) {
    if (app.id === 'github') {
        return <GitHubPermissions />;
    }

    return app.token_page && <TokenPage page={app.token_page} name={name} />;
}

function TokenPage({ page, name }: { page: string; name: string }) {
    return (
        <p className="text-body-sm text-muted-foreground">
            Get {name} from{' '}
            <a
                href={page}
                target="_blank"
                rel="noreferrer"
                className="break-words text-link hover:underline"
            >
                {page.replace('https://', '')}
            </a>
            . Give it access to only what your nanos need.
        </p>
    );
}
