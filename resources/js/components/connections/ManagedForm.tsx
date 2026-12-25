import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import ComposioNotice from '@/components/connections/ComposioNotice';
import NanoChoice from '@/components/connections/NanoChoice';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import type { ManagedPick } from '@/lib/composio';
import type { Access } from '@/lib/connections';
import { reveal } from '@/lib/reveal';

interface Props {
    pick: ManagedPick;
    /** Who gets it, unless they pick others. */
    access: Access;
    onClose: () => void;
}

/** Connects an app through Composio, which sends people to its sign-in and back here. */
export default function ManagedForm({ pick, access, onClose }: Props) {
    const name = reveal(pick.name).slice(0, 60);
    const { data, setData, transform, post, processing, errors } = useForm({
        app: pick.id,
        name,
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
        <form onSubmit={submit} className="space-y-4 rounded-xl border p-4">
            <h3 className="text-body font-medium">Connect {name} through Composio</h3>
            <ComposioNotice />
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
