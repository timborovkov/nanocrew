import { router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import RegisteredFields from '@/components/connections/RegisteredFields';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { stopsText } from '@/lib/registrars';
import type { RegisteredApp } from '@/lib/registrars';
import type { SharedProps } from '@/lib/types';

interface Props {
    apps: RegisteredApp[];
    /** Whether nobody else has an account here. */
    isAlone: boolean;
}

/** The apps someone registered with companies that let in no others. */
export default function RegisteredApps({ apps, isAlone }: Props) {
    return (
        <section aria-labelledby="registered-apps" className="mt-10">
            <h2 id="registered-apps" className="mb-1 text-heading3 font-medium">
                Apps you registered
            </h2>
            <p className="mb-3 text-body-sm text-muted-foreground">
                Nanocrew signs people in with these, at companies that let in no others.
            </p>
            <ul className="space-y-3">
                {apps.map((app) => (
                    <Row key={app.id} app={app} isAlone={isAlone} />
                ))}
            </ul>
        </section>
    );
}

function Row({ app, isAlone }: { app: RegisteredApp; isAlone: boolean }) {
    const [changing, setChanging] = useState(false);

    return (
        <li className="space-y-3 rounded-xl border p-4">
            <div>
                <h3 className="text-body font-medium">{app.name}</h3>
                <p className="text-body-sm text-muted-foreground">
                    {app.shared ? 'Everyone on this server signs in with it' : 'Only you use it'}
                </p>
                <p className="text-body-sm break-all text-muted-foreground">{app.client_id}</p>
            </div>
            {changing ? (
                <Change app={app} onClose={() => setChanging(false)} />
            ) : (
                <div className="flex flex-wrap gap-2">
                    {app.registrar && (
                        <Button variant="outline" size="sm" onClick={() => setChanging(true)}>
                            Change
                        </Button>
                    )}
                    {!app.shared && !isAlone && <Share app={app} />}
                    <ConfirmButton
                        label="Remove"
                        title={`Remove the app for ${app.name}?`}
                        action="Remove"
                        size="sm"
                        onConfirm={() =>
                            router.delete(`/settings/registered-apps/${app.id}`, {
                                preserveScroll: true,
                            })
                        }
                    >
                        {stopsText(app)} The app itself stays at {app.name} until you delete it
                        there.
                    </ConfirmButton>
                </div>
            )}
        </li>
    );
}

function Share({ app }: { app: RegisteredApp }) {
    const { runsInstall } = usePage<SharedProps>().props;
    const { post, processing, errors } = useForm<{ share?: string }>({});

    if (!runsInstall) {
        return null;
    }

    return (
        <>
            <ConfirmButton
                label="Let everyone use it"
                title={`Let everyone sign in with your app for ${app.name}?`}
                action="Let everyone use it"
                variant="outline"
                size="sm"
                disabled={processing}
                onConfirm={() =>
                    post(`/settings/registered-apps/${app.id}/share`, { preserveScroll: true })
                }
            >
                They sign in with their own accounts, and you don’t see each other’s.
                {app.registrar === 'google' &&
                    ' If it’s a personal app, Google only lets your own account in, so change it to one for several people first.'}
            </ConfirmButton>
            <Problem text={errors.share} className="w-full" />
        </>
    );
}

function Change({ app, onClose }: { app: RegisteredApp; onClose: () => void }) {
    const { data, setData, put, processing, errors } = useForm({
        client_id: app.client_id,
        client_secret: '',
    });
    const isOther = data.client_id.trim() !== app.client_id;

    function submit(event: FormEvent) {
        event.preventDefault();
        put(`/settings/registered-apps/${app.id}`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} className="space-y-4">
            <RegisteredFields
                clientId={data.client_id}
                clientSecret={data.client_secret}
                errors={errors}
                hint={
                    isOther
                        ? `This is another app. ${stopsText(app)}`
                        : 'With the same ID, everything that’s connected goes on.'
                }
                saved={!isOther}
                onChange={(field, value) => setData(field, value)}
            />
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Checking' : 'Save'}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}
