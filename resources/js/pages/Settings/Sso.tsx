import { Head, router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import ConfirmDialog from '@/components/login/ConfirmDialog';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { passkeySupport } from '@/lib/passkeys';
import { orSay } from '@/lib/saves';
import { noPassword, people } from '@/lib/sso';
import { useConfirm } from '@/lib/use-confirm';
import { withConfirm } from '@/lib/with-confirm';
import type { Confirm } from '@/lib/with-confirm';

const URL = '/settings/sso';

interface Setting {
    name: string;
    issuer: string;
    client_id: string;
    /** It never comes back here. */
    has_secret: boolean;
    domains: string;
    required: boolean;
}

interface Account {
    id: number;
    name: string;
    email: string;
    /** What the provider said last. */
    email_there: string | null;
    has_password: boolean;
    /** Theirs is in Settings, under Login. */
    is_you: boolean;
}

interface Props {
    setting: Setting | null;
    callbackAddress: string;
    /** Whether this browser logged in with it lately. */
    proved: boolean;
    /** How many people haven't connected theirs. */
    unconnected: number;
    withoutPassword: number;
    accounts: Account[];
    hasPassword: boolean;
    connected: boolean;
    /** Where whoever looks at this can use a passkey of theirs. */
    passkeyOrigin: string | null;
}

export default function Sso({ setting, callbackAddress, ...props }: Props) {
    const { confirm, dialog } = useConfirm();

    return (
        <div className="space-y-8">
            <Head title="Single sign-on" />
            <section aria-labelledby="provider">
                <h2 id="provider" className="mb-1 text-heading3 font-medium">
                    Single sign-on
                </h2>
                <p className="mb-4 text-body text-muted-foreground">
                    Let people log in with an account they have already, at Google, Microsoft,
                    Authentik, Keycloak or any other provider with OpenID Connect. Make an app
                    there, and give it this return address:
                </p>
                <div className="space-y-4">
                    <CopyLine label="Return address" text={callbackAddress} />
                    {/* What was typed is only about the provider that's saved... */}
                    <ProviderForm
                        key={setting?.issuer}
                        setting={setting}
                        withoutPassword={props.withoutPassword}
                        confirm={confirm}
                    />
                </div>
            </section>
            {setting && (
                <>
                    <Requirement
                        name={setting.name}
                        required={setting.required}
                        proved={props.proved}
                        unconnected={props.unconnected}
                        confirm={confirm}
                    />
                    <Accounts name={setting.name} accounts={props.accounts} confirm={confirm} />
                    <TurnOff
                        name={setting.name}
                        withoutPassword={props.withoutPassword}
                        confirm={confirm}
                    />
                </>
            )}
            <ConfirmDialog
                {...dialog}
                hasPassword={props.hasPassword}
                provider={props.connected ? setting?.name : undefined}
                hasPasskey={passkeySupport(props.passkeyOrigin) === 'ready'}
            />
        </div>
    );
}

interface ProviderFormProps {
    setting: Setting | null;
    withoutPassword: number;
    confirm: Confirm;
}

function ProviderForm({ setting, withoutPassword, confirm }: ProviderFormProps) {
    const [failure, setFailure] = useState<string>();
    const form = useForm({
        name: setting?.name ?? '',
        issuer: setting?.issuer ?? '',
        client_id: setting?.client_id ?? '',
        client_secret: '',
        domains: setting?.domains ?? '',
    });
    const { data, errors, setData } = form;
    // A secret is only for the provider it was entered for...
    const keepsSecret = Boolean(setting?.has_secret) && data.issuer === setting?.issuer;
    const isAnother =
        setting && (data.issuer !== setting.issuer || data.client_id !== setting.client_id);

    function save() {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            form.transform((typed) => ({ ...typed, client_secret: typed.client_secret || null }));
            form.put(URL, {
                preserveScroll: true,
                preserveState: true,
                ...orSay(setFailure),
                onSuccess: () => form.reset('client_secret'),
                onError: (refused) => {
                    if ('confirm' in refused) {
                        ask();
                    }
                },
            });
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        save();
    }

    return (
        <form onSubmit={submit} className="space-y-4">
            <Field
                label="Name"
                hint="People see it on the button, such as “Log in with Google”."
                error={errors.name}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.name}
                        maxLength={40}
                        autoComplete="off"
                        required
                        onChange={(event) => setData('name', event.target.value)}
                    />
                )}
            </Field>
            <Field
                label="Issuer address"
                hint="For Google, it’s https://accounts.google.com."
                error={errors.issuer}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.issuer}
                        inputMode="url"
                        maxLength={500}
                        autoComplete="off"
                        spellCheck={false}
                        required
                        onChange={(event) => setData('issuer', event.target.value)}
                    />
                )}
            </Field>
            <Field label="Client ID" error={errors.client_id}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.client_id}
                        maxLength={500}
                        autoComplete="off"
                        spellCheck={false}
                        required
                        onChange={(event) => setData('client_id', event.target.value)}
                    />
                )}
            </Field>
            <SecretField
                label={keepsSecret ? 'Client secret' : 'Client secret (if it has one)'}
                hint="You can’t see it again."
                saved={keepsSecret}
                value={data.client_secret}
                error={errors.client_secret}
                required={false}
                onChange={(secret) => setData('client_secret', secret)}
            />
            <Field
                label="Who may join without an invite (optional)"
                hint="Mail domains with commas between them, such as example.com. Anyone with an address there can make an account. Without any, people need an invite."
                error={errors.domains}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.domains}
                        maxLength={2000}
                        autoComplete="off"
                        spellCheck={false}
                        onChange={(event) => setData('domains', event.target.value)}
                    />
                )}
            </Field>
            {isAnother && (
                <p className="text-body wrap-anywhere">
                    With another issuer, people have to connect it again in Settings, under Login.
                    Some providers also need that for another client ID.{' '}
                    {noPassword(withoutPassword)}
                </p>
            )}
            <div className="flex items-center gap-3">
                <Button type="submit" disabled={form.processing}>
                    Save
                </Button>
                <p role="status" className="text-body-sm text-muted-foreground">
                    {form.recentlySuccessful && !form.isDirty ? 'Saved' : ''}
                </p>
            </div>
            <Problem text={failure} />
        </form>
    );
}

interface RequirementProps {
    name: string;
    required: boolean;
    proved: boolean;
    unconnected: number;
    confirm: Confirm;
}

function Requirement({ name, required, proved, unconnected, confirm }: RequirementProps) {
    const [failure, setFailure] = useState<string>();

    function change() {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            router.visit(`${URL}/required`, {
                method: required ? 'delete' : 'post',
                preserveScroll: true,
                preserveState: true,
                ...orSay(setFailure),
                onError: (errors) => (errors.confirm ? ask() : setFailure(errors.required)),
            });
        });
    }

    return (
        <section aria-labelledby="required">
            <h2 id="required" className="mb-1 text-heading3 font-medium">
                {required ? 'It’s the only way to log in' : 'Make it the only way to log in'}
            </h2>
            <p className="mb-4 text-body wrap-anywhere text-muted-foreground">
                {required
                    ? `Passwords and passkeys don’t log anyone in. Everyone logs in with ${name} at least once a week.`
                    : `Then passwords and passkeys don’t log anyone in, and everyone logs in with ${name} at least once a week.`}{' '}
                If {name} breaks, run <code className="font-mono">nanocrew stop-requiring-sso</code>{' '}
                on the server.
            </p>
            {required && (
                <Button variant="secondary" onClick={change}>
                    Allow passwords again
                </Button>
            )}
            {!required && proved && (
                <ConfirmButton
                    label={`Require ${name}`}
                    title={`Log in only with ${name}?`}
                    action="Require it"
                    variant="outline"
                    onConfirm={change}
                >
                    Everyone who logged in another way is logged out.{' '}
                    {unconnected > 0 &&
                        `${people(unconnected)} here ${unconnected === 1 ? 'hasn’t' : 'haven’t'} connected ${name} yet, and can do that with their password when they log in.`}
                </ConfirmButton>
            )}
            {!required && !proved && (
                <p className="text-body wrap-anywhere">
                    Connect {name} in Settings, under Login, or log in with it here first. Then you
                    know that it works.
                </p>
            )}
            <Problem text={failure} className="mt-2" />
        </section>
    );
}

interface AccountsProps {
    name: string;
    accounts: Account[];
    confirm: Confirm;
}

function Accounts({ name, accounts, confirm }: AccountsProps) {
    const [failure, setFailure] = useState<string>();

    function disconnect(id: number) {
        setFailure(undefined);
        withConfirm(confirm, (ask) =>
            router.delete(`${URL}/accounts/${id}`, {
                preserveScroll: true,
                preserveState: true,
                ...orSay(setFailure),
                onError: (errors) => (errors.confirm ? ask() : setFailure(errors.account)),
            }),
        );
    }

    return (
        <section aria-labelledby="accounts">
            <h2 id="accounts" className="mb-1 text-heading3 font-medium">
                Who’s connected
            </h2>
            <p className="mb-4 text-body wrap-anywhere text-muted-foreground">
                {accounts.length > 0
                    ? `Whoever has the account at ${name} gets in here as that person.`
                    : 'Nobody yet.'}
            </p>
            {accounts.length > 0 && (
                <ul className="divide-y divide-border rounded-lg border border-border">
                    {accounts.map((account) => (
                        <li key={account.id} className="flex items-center gap-3 px-3 py-2">
                            <div className="min-w-0 flex-1 wrap-anywhere">
                                <p className="text-body">
                                    {account.name}{' '}
                                    <span className="text-muted-foreground">{account.email}</span>
                                </p>
                                <p className="text-body-sm text-muted-foreground">
                                    {account.email_there
                                        ? `At ${name}: ${account.email_there}`
                                        : `${name} didn’t say which email address`}
                                </p>
                            </div>
                            {account.is_you ? (
                                <span className="text-body-sm text-muted-foreground">You</span>
                            ) : (
                                <ConfirmButton
                                    label="Disconnect"
                                    title={`Disconnect ${account.name}?`}
                                    action="Disconnect"
                                    onConfirm={() => disconnect(account.id)}
                                >
                                    This logs them out everywhere. They can connect {name} again
                                    with their password. Do this if they got a new account there, or
                                    if this one isn’t theirs.
                                </ConfirmButton>
                            )}
                        </li>
                    ))}
                </ul>
            )}
            <Problem text={failure} className="mt-2" />
        </section>
    );
}

interface TurnOffProps {
    name: string;
    withoutPassword: number;
    confirm: Confirm;
}

function TurnOff({ name, withoutPassword, confirm }: TurnOffProps) {
    const [failure, setFailure] = useState<string>();

    function turnOff() {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            router.delete(URL, {
                preserveScroll: true,
                ...orSay(setFailure),
                onError: ask,
            });
        });
    }

    return (
        <div>
            <ConfirmButton
                label="Turn off single sign-on"
                title="Turn off single sign-on?"
                action="Turn off"
                onConfirm={turnOff}
            >
                Nobody can log in with {name} any more, only with a password or passkey.{' '}
                {noPassword(withoutPassword)} If you connect the same provider again, their accounts
                still fit.
            </ConfirmButton>
            <Problem text={failure} className="mt-2" />
        </div>
    );
}
