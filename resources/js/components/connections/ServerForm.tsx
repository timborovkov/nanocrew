import { useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import KeyGuide from '@/components/connections/KeyGuide';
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
import {
    firstName,
    GIT_HINT,
    isConnected,
    nameHint,
    placeOf,
    SIGN_IN_OPTIONS,
} from '@/lib/connections';
import type { Access, App, Preset } from '@/lib/connections';
import { takeFocus } from '@/lib/focus';
import type { Registrar } from '@/lib/registrars';
import type { Pickable, Server } from '@/lib/types';

interface Props {
    preset: Preset;
    /** The company it's from, if that only lets in registered apps. */
    registrar?: Registrar;
    redirectAddress: string;
    /** Whether nobody else has an account here. */
    isAlone: boolean;
    /** Who gets it, unless they pick others. */
    access: Access;
    /** What this person has connected, since they can have several accounts of one app. */
    servers: Server[];
    /** Connects the same app through Composio, if that's on and has it. */
    onManaged?: () => void;
    onClose: () => void;
}

/** Connects a server, with a key or after registering an app for it, if it needs one of those. */
export default function ServerForm(props: Props) {
    const { preset, registrar, redirectAddress, isAlone, onManaged, onClose } = props;

    const [registering, setRegistering] = useState(false);
    const takesKey = Boolean(preset.app?.token_page);

    if (!registrar || registrar.ready) {
        return <Connect {...props} />;
    }

    // Making a key is less work than registering an app...
    if (takesKey && !registering) {
        return (
            <Connect
                {...props}
                preset={{ ...preset, signIn: 'token' }}
                onRegister={() => setRegistering(true)}
            />
        );
    }

    return (
        <section
            ref={takeFocus}
            tabIndex={-1}
            aria-labelledby="set-up"
            className="space-y-4 rounded-xl border p-4 outline-none"
        >
            <h3 id="set-up" className="text-body font-medium">
                Set up {preset.name}
            </h3>
            <div className="flex flex-wrap gap-2 empty:hidden">
                {onManaged && <ThroughComposio onClick={onManaged} />}
                {takesKey && (
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={() => setRegistering(false)}
                    >
                        Use an API key instead
                    </Button>
                )}
            </div>
            <RegisterApp
                registrar={registrar}
                redirectAddress={redirectAddress}
                isAlone={isAlone}
                onCancel={onClose}
            />
        </section>
    );
}

function ThroughComposio({ onClick }: { onClick: () => void }) {
    return (
        <Button type="button" variant="outline" size="sm" onClick={onClick}>
            Connect through Composio instead
        </Button>
    );
}

interface ConnectProps extends Props {
    /** Registers an app, for a company where nobody can sign in without one yet. */
    onRegister?: () => void;
}

function Connect(props: ConnectProps) {
    const { preset, registrar, redirectAddress, access, servers, onClose } = props;
    const { app } = preset;
    const [onlyRead, setOnlyRead] = useState(true);
    const form = useServerForm(preset, access, servers);
    const isAnother = app !== undefined && isConnected(app, servers);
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
        <form
            ref={takeFocus}
            tabIndex={-1}
            aria-labelledby="connect"
            onSubmit={submit}
            className="space-y-4 rounded-xl border p-4 outline-none"
        >
            <h3 id="connect" className="text-body font-medium">
                {titleFor(app, isAnother)}
            </h3>
            {app && (
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    At {placeOf(app, form.data.sign_in, onlyRead)}
                </p>
            )}
            {preset.unchecked && (
                <p className="text-body-sm">
                    This one is from the public list, and Nanocrew hasn’t checked it. Only connect
                    it if you know whose address this is.
                </p>
            )}
            <NameField form={form} preset={preset} servers={servers} isAnother={isAnother} />
            {!app && <CustomFields form={form} />}
            {oauth ? (
                <OwnPage
                    form={form}
                    app={app}
                    isAnother={isAnother}
                    registrar={registrar}
                    redirectAddress={redirectAddress}
                />
            ) : (
                <WithSecret
                    form={form}
                    app={app}
                    registrar={registrar}
                    onRegister={props.onRegister}
                    onManaged={props.onRegister && props.onManaged}
                />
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

function titleFor(app: App | undefined, isAnother: boolean): string {
    if (!app) {
        return 'Connect a server';
    }

    return isAnother ? `Connect another ${app.name} account` : `Connect ${app.name}`;
}

function useServerForm(preset: Preset, access: Access, servers: Server[]) {
    return useForm({
        name: firstName(preset.name, servers),
        address: preset.address,
        sign_in: preset.signIn,
        header_name: preset.headerName,
        secret: '',
        expires_on: '',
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

    if (oauth && registrar) {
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

interface NameFieldProps {
    form: ServerFormState;
    preset: Preset;
    servers: Server[];
    isAnother: boolean;
}

/** The names of well-known ones only matter once there's a second account, or another one like that. */
function NameField({ form, preset, servers, isAnother }: NameFieldProps) {
    const { data, setData, errors } = form;
    const { app, name } = preset;
    const isTaken = firstName(name, servers) !== name;

    if (app && !isAnother && !isTaken && !errors.name && data.name === name) {
        return null;
    }

    return (
        <Field
            label="Name"
            hint={app && (isAnother || isTaken) ? nameHint(app.name) : undefined}
            error={errors.name}
        >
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
    /** Whether they have an account of it here already. */
    isAnother: boolean;
    registrar?: Registrar;
    redirectAddress: string;
}

function OwnPage({ form, app, isAnother, registrar, redirectAddress }: OwnPageProps) {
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
                back here.{isAnother && ' If you aren’t asked which account, sign out there first.'}
            </p>
            {registrar ? (
                <>
                    <Problem text={errors.client_id} />
                    {app?.token_page && <UseKey form={form} />}
                </>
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
                    {app?.token_page && <UseKey form={form} />}
                    <Button type="button" variant="ghost" size="sm" onClick={() => setOwnApp(true)}>
                        Use my own app
                    </Button>
                </div>
            )}
        </>
    );
}

function UseKey({ form: { setData } }: { form: ServerFormState }) {
    return (
        <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setData('sign_in', 'token')}
        >
            Use an API key instead
        </Button>
    );
}

interface WithSecretProps {
    form: ServerFormState;
    app?: App;
    registrar?: Registrar;
    onRegister?: () => void;
    onManaged?: () => void;
}

/** What a server wants to know someone by, if that isn't a sign-in on its own page. */
function WithSecret({ form, app, registrar, onRegister, onManaged }: WithSecretProps) {
    const { data, setData, errors } = form;
    // An app that also works another way, where a key is only their choice...
    const usual = app && app.sign_in !== 'token' ? app.sign_in : undefined;

    if (data.sign_in === 'none') {
        return app?.token_page && <UseKey form={form} />;
    }

    function leaveKey() {
        if (onRegister) {
            onRegister();
        } else if (usual) {
            setData((fields) => ({ ...fields, sign_in: usual, secret: '' }));
        }
    }

    return (
        <>
            {usual && (
                <div className="flex flex-wrap gap-2">
                    <Button type="button" variant="outline" size="sm" onClick={leaveKey}>
                        {leaveLabel(usual === 'none', Boolean(onRegister))}
                    </Button>
                    {onManaged && <ThroughComposio onClick={onManaged} />}
                </div>
            )}
            {app && <KeyGuide app={app} registrar={registrar} />}
            <WayInFields
                signIn={data.sign_in}
                onComputers={data.on_computers}
                tokenLabel={usual || app?.id === 'google-maps' ? 'API key' : undefined}
                header_name={data.header_name}
                secret={data.secret}
                expires_on={data.expires_on}
                errors={errors}
                onChange={(field, value) => setData(field, value)}
            />
        </>
    );
}

function leaveLabel(worksWithout: boolean, needsApp: boolean): string {
    if (worksWithout) {
        return 'Go on without one';
    }

    return needsApp ? 'Register an app and sign in instead' : 'Sign in instead';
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
