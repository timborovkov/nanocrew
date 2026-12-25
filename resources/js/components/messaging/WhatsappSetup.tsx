import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import type { Callback, ChatApp } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ifOffline, inBackground } from '@/lib/saves';

const URL = '/settings/messaging/apps/whatsapp';

/** Only for whoever installed Nanocrew. */
export default function WhatsappSetup({ app }: { app: ChatApp | null }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors, reset } = useForm({
        phone_id: '',
        account_id: '',
        access_token: '',
        app_secret: '',
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put(URL, { preserveScroll: true, ...ifOffline(setOffline), onSuccess: () => reset() });
    }

    return (
        <>
            <p className="mb-4 text-body text-muted-foreground">
                Everyone on this install shares one number. It has to be one that no phone uses for
                WhatsApp, and this server needs a public https address. Only you see this part.
            </p>
            {app && (
                <p className="mb-4 text-body wrap-anywhere">
                    Set up as <span className="font-medium">{app.workspace}</span>, {app.number}.
                </p>
            )}
            {app?.problem && (
                <p role="status" className="mb-4 text-body-sm text-warning">
                    {app.problem}
                </p>
            )}
            {app?.callback && <CallHere callback={app.callback} />}
            {!app && <Steps />}
            <form autoComplete="off" onSubmit={save} className="space-y-4">
                <IdField
                    label="Phone number ID"
                    value={data.phone_id}
                    error={errors.phone_id}
                    onChange={(id) => setData('phone_id', id)}
                />
                <IdField
                    label="WhatsApp Business Account ID"
                    value={data.account_id}
                    error={errors.account_id}
                    onChange={(id) => setData('account_id', id)}
                />
                <SecretField
                    label="Access token"
                    hint="A system user’s token. The temporary one stops working after a day."
                    value={data.access_token}
                    error={errors.access_token}
                    onChange={(token) => setData('access_token', token)}
                />
                <SecretField
                    label="App secret"
                    hint="In the app at Meta, under App settings, Basic. You can’t see either of them again."
                    value={data.app_secret}
                    error={errors.app_secret ?? offline}
                    onChange={(secret) => setData('app_secret', secret)}
                />
                <div className="flex flex-wrap gap-2">
                    <Button
                        type="submit"
                        variant={app ? 'outline' : 'default'}
                        disabled={processing}
                    >
                        Save
                    </Button>
                    {app && (
                        <ConfirmButton
                            label="Remove WhatsApp"
                            title="Remove WhatsApp?"
                            action="Remove WhatsApp"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(URL, {
                                    ...inBackground,
                                    ...ifOffline(setOffline),
                                    onStart: () => setOffline(undefined),
                                })
                            }
                        >
                            Nobody on this install can write to their nanos from WhatsApp any more.
                            The number stays in your account at Meta.
                        </ConfirmButton>
                    )}
                </div>
            </form>
        </>
    );
}

function Steps() {
    return (
        <>
            <p className="mb-4 text-body">
                Meta doesn’t allow every use of AI on WhatsApp, and can close an account. Read{' '}
                <Link to="https://www.whatsapp.com/legal/business-solution-terms">its terms</Link>{' '}
                before you use a number that matters to you.
            </p>
            <ol className="mb-4 list-decimal space-y-2 pl-5 text-body">
                <li>
                    <Link to="https://developers.facebook.com/apps/creation/">
                        Create an app at Meta
                    </Link>{' '}
                    and add WhatsApp to it. It shows you both ids and gives you a number to try it
                    with.
                </li>
                <li>
                    In the business settings, add a system user who may use the app and the WhatsApp
                    account. Generate a token with{' '}
                    <code className="font-mono text-body-sm wrap-anywhere">
                        whatsapp_business_messaging
                    </code>{' '}
                    and{' '}
                    <code className="font-mono text-body-sm wrap-anywhere">
                        whatsapp_business_management
                    </code>
                    .
                </li>
                <li>Save it all here. After that, you get an address to paste at Meta.</li>
            </ol>
        </>
    );
}

/** What to paste at Meta. It stays, because someone may have to do it again there. */
function CallHere({ callback }: { callback: Callback }) {
    return (
        <div className="mb-6 space-y-3">
            <p role="status" className="text-body">
                {callback.works
                    ? 'Messages arrive. These are the values Meta has:'
                    : 'Nothing has come from Meta yet. In the app there, under WhatsApp, Configuration, paste these two and subscribe to “messages”. Then publish the app, and send the number a message.'}
            </p>
            <CopyLine label="Callback URL" text={callback.address} />
            <CopyLine label="Verify token" text={callback.token} />
        </div>
    );
}

function Link({ to, children }: { to: string; children: string }) {
    return (
        <a
            href={to}
            target="_blank"
            rel="noreferrer"
            className="font-medium text-link hover:underline"
        >
            {children}
        </a>
    );
}

interface IdProps {
    label: string;
    value: string;
    error?: string;
    onChange: (value: string) => void;
}

function IdField({ label, value, error, onChange }: IdProps) {
    return (
        <Field label={label} error={error}>
            {(control) => (
                <Input
                    {...control}
                    inputMode="numeric"
                    autoComplete="off"
                    required
                    value={value}
                    onChange={(event) => onChange(event.target.value)}
                />
            )}
        </Field>
    );
}
