import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import CarrierFields from '@/components/CarrierFields';
import SetupButtons from '@/components/messaging/SetupButtons';
import type { ChatApp } from '@/components/messaging/types';
import type { CarrierAccount } from '@/lib/carriers';
import { ifOffline } from '@/lib/saves';

const URL = '/settings/messaging/apps/sms';

/** Only for whoever installed Nanocrew. */
export default function SmsSetup({ app }: { app: ChatApp | null }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors, reset } = useForm<CarrierAccount>({
        carrier: app?.carrier ?? 'twilio',
        account: '',
        token: '',
        public_key: '',
        number: app?.number ?? '',
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put(URL, {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('account', 'token', 'public_key'),
        });
    }

    return (
        <>
            <p className="mb-4 text-body text-muted-foreground">
                Everyone on this install shares one number, and its phone company charges for each
                message. Get one that has SMS in your country. Only you see this part.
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
                <CarrierFields
                    values={data}
                    errors={{ ...errors, number: errors.number ?? offline }}
                    use="texts"
                    saved={app !== null && data.carrier === app.carrier}
                    needsToken
                    onChange={(changed) => setData({ ...data, ...changed })}
                />
                <SetupButtons
                    url={URL}
                    isSetUp={app !== null}
                    processing={processing}
                    remove="Remove SMS"
                    onProblem={setOffline}
                >
                    Nobody on this install can text their nanos any more. The number stays in your
                    account there, which goes on charging for it.
                </SetupButtons>
            </form>
        </>
    );
}
