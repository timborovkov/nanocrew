import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import CopyLine from '@/components/CopyLine';
import OutLink from '@/components/messaging/OutLink';
import TextField from '@/components/messaging/TextField';
import type { Callback, ChatApp } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { ifOffline, inBackground } from '@/lib/saves';
import { cn } from '@/lib/utils';

const URL = '/settings/messaging/apps/teams';

/** Only for whoever installed Nanocrew. */
export default function TeamsSetup({ app }: { app: ChatApp | null }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, put, processing, errors, reset } = useForm({
        app_id: '',
        tenant_id: '',
        client_secret: '',
    });

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        put(URL, { preserveScroll: true, ...ifOffline(setOffline), onSuccess: () => reset() });
    }

    return (
        <>
            <p className="mb-4 text-body text-muted-foreground">
                It works for people in one company on Microsoft 365, and someone who manages Teams
                there has to allow it. This server needs a public https address. Only you see this
                part.
            </p>
            {app?.problem && (
                <p role="status" className="mb-4 text-body-sm text-warning">
                    {app.problem}
                </p>
            )}
            {app?.callback && <CallHere callback={app.callback} heard={app.heard} />}
            {!app && <Steps />}
            <form autoComplete="off" onSubmit={save} className="space-y-4">
                <TextField
                    label="Application (client) ID"
                    value={data.app_id}
                    error={errors.app_id}
                    onChange={(id) => setData('app_id', id)}
                />
                <TextField
                    label="Directory (tenant) ID"
                    value={data.tenant_id}
                    error={errors.tenant_id}
                    onChange={(id) => setData('tenant_id', id)}
                />
                <SecretField
                    label="Client secret"
                    saved={app !== null}
                    hint="Its value, not its ID. It runs out on the day you picked at Microsoft. You can’t see it again here."
                    value={data.client_secret}
                    error={errors.client_secret ?? offline}
                    onChange={(secret) => setData('client_secret', secret)}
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
                            label="Remove Teams"
                            title="Remove Teams?"
                            action="Remove Teams"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(URL, {
                                    ...inBackground,
                                    ...ifOffline(setOffline),
                                    onStart: () => setOffline(undefined),
                                })
                            }
                        >
                            Nobody on this install can write to their nanos from Teams any more. The
                            app stays at Microsoft until you delete it there.
                        </ConfirmButton>
                    )}
                </div>
            </form>
        </>
    );
}

function Steps() {
    return (
        <ol className="mb-4 list-decimal space-y-2 pl-5 text-body">
            <li>
                <OutLink to="https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade">
                    Register an app
                </OutLink>{' '}
                at Microsoft for your company only. It shows you both ids. Under Certificates &amp;
                secrets, add a client secret.
            </li>
            <li>
                <OutLink to="https://portal.azure.com/#create/Microsoft.AzureBot">
                    Create an Azure Bot
                </OutLink>{' '}
                with that app, as single tenant. Under Channels, add Microsoft Teams.
            </li>
            <li>
                Save it all here. After that, you get an address for the bot and an app to upload in
                Teams.
            </li>
        </ol>
    );
}

/** What's left to do at Microsoft. It stays, because someone may have to do it again there. */
function CallHere({ callback, heard }: { callback: Callback; heard: boolean }) {
    return (
        <div className="mb-6 space-y-3">
            <p role="status" className="text-body">
                {heard
                    ? 'Messages arrive. This is the address Microsoft has:'
                    : 'Nothing has come from Teams yet. In the Azure Bot, under Configuration, paste this as the messaging endpoint:'}
            </p>
            <CopyLine label="Messaging endpoint" text={callback.address} />
            <p className="text-body">
                Then upload the app in Teams, under Apps, Manage your apps. Whoever manages Teams
                can upload it for the whole company.
            </p>
            <a
                href={`${URL}/package`}
                download
                className={cn(buttonVariants({ variant: 'outline' }))}
            >
                Download the Teams app
            </a>
        </div>
    );
}
