import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import ComposioNotice from '@/components/connections/ComposioNotice';
import NanoChoice from '@/components/connections/NanoChoice';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { ManagedPick } from '@/lib/composio';
import { firstName, nameHint } from '@/lib/connections';
import type { Access } from '@/lib/connections';
import { reveal } from '@/lib/reveal';
import type { Server } from '@/lib/types';
import { takeFocus } from '@/lib/focus';

interface Props {
    pick: ManagedPick;
    /** Who gets it, unless they pick others. */
    access: Access;
    /** What this person has connected, since they can have several accounts of one app. */
    servers: Server[];
    onClose: () => void;
}

/** Connects an app through Composio, which sends people to its sign-in and back here. */
export default function ManagedForm({ pick, access, servers, onClose }: Props) {
    const name = reveal(pick.name).slice(0, 60);
    const isAnother = servers.some((server) => server.managed_app === pick.id);
    const { data, setData, transform, post, processing, errors } = useForm({
        app: pick.id,
        name: firstName(name, servers),
        address: '',
        ...access,
    });

    function submit(event: FormEvent) {
        event.preventDefault();
        transform(({ app, name, all_nanos, nano_ids }) => ({
            app,
            name,
            nano_ids: all_nanos ? null : nano_ids,
        }));
        post('/settings/composio/apps', { preserveScroll: true });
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
                Connect {isAnother ? `another ${name} account` : name} through Composio
            </h3>
            <ComposioNotice />
            {isAnother && (
                <p className="text-body-sm text-muted-foreground">
                    You’ll sign in on the app’s own page. If you aren’t asked which account, sign
                    out there first.
                </p>
            )}
            <Field
                label="Name"
                hint={isAnother || !firstName(name, servers) ? nameHint(name) : undefined}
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
            <fieldset>
                <legend className="mb-2 text-body font-medium">Who may use it</legend>
                <NanoChoice
                    access={data}
                    onChange={(chosen) => setData((fields) => ({ ...fields, ...chosen }))}
                />
            </fieldset>
            <Problem text={errors.address ?? errors.app} />
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Connecting' : 'Continue'}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}
