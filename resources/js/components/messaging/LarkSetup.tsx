import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Choice from '@/components/Choice';
import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import OutLink from '@/components/messaging/OutLink';
import TextField from '@/components/messaging/TextField';
import type { ChatApp } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import { ifOffline, inBackground } from '@/lib/saves';

const URL = '/settings/messaging/apps/lark';

const PLACES = [
    { value: 'lark', label: 'Lark' },
    { value: 'feishu', label: 'Feishu' },
] as const;
const CONSOLES = { lark: 'https://open.larksuite.com/app', feishu: 'https://open.feishu.cn/app' };

type Place = keyof typeof CONSOLES;

/** What the app may do there, in the form that the console takes. */
const PERMISSIONS = JSON.stringify({
    scopes: {
        tenant: [
            'im:message.p2p_msg:readonly',
            'im:message:readonly',
            'im:message:send_as_bot',
            'im:message.reactions:write_only',
            'contact:contact.base:readonly',
            'contact:user.base:readonly',
        ],
        user: [],
    },
});

/** Only for whoever installed Nanocrew. */
export default function LarkSetup({ app }: { app: ChatApp | null }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors, reset } = useForm<{
        place: Place;
        app_id: string;
        app_secret: string;
    }>({
        place: app?.address.includes('feishu.cn') ? 'feishu' : 'lark',
        app_id: '',
        app_secret: '',
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put(URL, {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('app_id', 'app_secret'),
        });
    }

    return (
        <>
            <p className="mb-4 text-body text-muted-foreground">
                Everyone on this install shares one app, in your own company. It works without a
                public address. Only you see this part.
            </p>
            {app?.problem && (
                <p role="status" className="mb-4 text-body-sm text-warning">
                    {app.problem}
                </p>
            )}
            {app && <Rest heard={app.heard} />}
            <form autoComplete="off" onSubmit={save} className="space-y-4">
                <Field label="Where your company is" error={errors.place}>
                    {(control) => (
                        <Choice<Place>
                            {...control}
                            options={PLACES}
                            value={data.place}
                            onChange={(place) => setData('place', place)}
                        />
                    )}
                </Field>
                {!app && <Start place={data.place} />}
                <TextField
                    label="App ID"
                    hint="It starts with cli_."
                    value={data.app_id}
                    error={errors.app_id}
                    onChange={(id) => setData('app_id', id)}
                />
                <SecretField
                    label="App secret"
                    saved={app !== null}
                    hint="You can’t see it again here."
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
                            label="Remove Lark"
                            title="Remove Lark?"
                            action="Remove Lark"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(URL, {
                                    ...inBackground,
                                    ...ifOffline(setOffline),
                                    onStart: () => setOffline(undefined),
                                })
                            }
                        >
                            Nobody on this install can write to their nanos from there any more. The
                            app itself stays in your company until you delete it there.
                        </ConfirmButton>
                    )}
                </div>
            </form>
        </>
    );
}

/** What to do there first. */
function Start({ place }: { place: Place }) {
    return (
        <>
            <ol className="list-decimal space-y-2 pl-5 text-body">
                <li>
                    <OutLink to={CONSOLES[place]}>Create a custom app</OutLink> there, and add the
                    Bot feature to it.
                </li>
                <li>Under Permissions, import this:</li>
            </ol>
            <CopyLine label="Permissions" text={PERMISSIONS} />
            <p className="text-body">
                Then save the app’s ID and secret here. They’re under Credentials &amp; Basic Info.
            </p>
        </>
    );
}

/** What's left to do there. It only works while this server is connected, so it comes after saving. */
function Rest({ heard }: { heard: boolean }) {
    if (heard) {
        return (
            <p role="status" className="mb-4 text-body">
                Messages arrive.
            </p>
        );
    }

    return (
        <div className="mb-6 space-y-3 text-body">
            <p role="status">Nothing has come from there yet. In the app’s console:</p>
            <ol className="list-decimal space-y-2 pl-5">
                <li>
                    Under Events &amp; Callbacks, choose to receive events through a persistent
                    connection.
                </li>
                <li>
                    Add the event{' '}
                    <code className="font-mono text-body-sm wrap-anywhere">
                        im.message.receive_v1
                    </code>
                    .
                </li>
                <li>
                    Create a version for everyone who should use it, and publish it. Whoever manages
                    your company there may have to allow it.
                </li>
            </ol>
        </div>
    );
}
