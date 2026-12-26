import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import TextField from '@/components/messaging/TextField';
import type { ChatApp } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import { ifOffline, inBackground } from '@/lib/saves';

const URL = '/settings/messaging/apps/sms';

/** Only for whoever installed Nanocrew. */
export default function SmsSetup({ app }: { app: ChatApp | null }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors, reset } = useForm({
        account_sid: '',
        auth_token: '',
        number: app?.number ?? '',
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put(URL, {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('account_sid', 'auth_token'),
        });
    }

    return (
        <>
            <p className="mb-4 text-body text-muted-foreground">
                Everyone on this install shares one number at{' '}
                <a
                    href="https://console.twilio.com"
                    target="_blank"
                    rel="noreferrer"
                    className="font-medium text-link hover:underline"
                >
                    Twilio
                </a>
                , which charges for each message. Get one there that has SMS in your country. This
                server asks for new messages itself, so it needs no public address. Only you see
                this part.
            </p>
            {app && (
                <p className="mb-4 text-body wrap-anywhere">
                    Set up with <span className="font-medium">{app.number}</span>.
                </p>
            )}
            {app?.problem && (
                <p role="status" className="mb-4 text-body-sm text-warning">
                    {app.problem}
                </p>
            )}
            <form autoComplete="off" onSubmit={save} className="space-y-4">
                <TextField
                    label="Account SID"
                    hint="It starts with AC."
                    value={data.account_sid}
                    error={errors.account_sid}
                    onChange={(sid) => setData('account_sid', sid)}
                />
                <SecretField
                    label="Auth token"
                    saved={app !== null}
                    hint="Right below the SID at Twilio. You can’t see it again here."
                    value={data.auth_token}
                    error={errors.auth_token}
                    onChange={(token) => setData('auth_token', token)}
                />
                <TextField
                    label="Phone number"
                    hint="With a plus and its country, such as +4915112345678."
                    type="tel"
                    value={data.number}
                    error={errors.number ?? offline}
                    onChange={(number) => setData('number', number)}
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
                            label="Remove SMS"
                            title="Remove SMS?"
                            action="Remove SMS"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(URL, {
                                    ...inBackground,
                                    ...ifOffline(setOffline),
                                    onStart: () => setOffline(undefined),
                                })
                            }
                        >
                            Nobody on this install can text their nanos any more. The number stays
                            in your Twilio account, which goes on charging for it.
                        </ConfirmButton>
                    )}
                </div>
            </form>
        </>
    );
}
