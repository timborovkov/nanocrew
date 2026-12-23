import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { PLACES } from '@/lib/places';
import type { PlaceCard } from '@/lib/types';

/** Connects a place, or replaces its key. */
export default function KeyForm({ card, onClose }: { card: PlaceCard; onClose: () => void }) {
    const { keyLabel, keyHelp } = PLACES[card.place];
    const { data, setData, put, processing, errors } = useForm({ key: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        put(`/settings/computers/${card.place}/key`, { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} className="w-full space-y-4">
            <p className="text-body-sm text-muted-foreground">{keyHelp}</p>
            <Field
                label={keyLabel}
                hint="Stored encrypted. You can replace it, but not see it again."
                error={errors.key}
            >
                {(control) => (
                    <Input
                        {...control}
                        type="password"
                        value={data.key}
                        autoComplete="off"
                        spellCheck={false}
                        maxLength={500}
                        required
                        onChange={(event) => setData('key', event.target.value)}
                    />
                )}
            </Field>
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
