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
    const form = useForm({ key: '' });
    const { data, processing } = form;
    // Only there when the key is for another account...
    const { key: problem, account: leftBehind } = form.errors as Record<string, string | undefined>;

    function save(forget: boolean) {
        form.transform((input) => ({ ...input, forget }));
        form.put(`/settings/computers/${card.place}/key`, {
            preserveScroll: true,
            onSuccess: onClose,
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        save(false);
    }

    return (
        <form onSubmit={submit} className="w-full space-y-4">
            <p className="text-body-sm text-muted-foreground">{keyHelp}</p>
            <Field
                label={keyLabel}
                hint="Stored encrypted. You can replace it, but not see it again."
                error={problem}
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
                        onChange={(event) => {
                            // What was said about the last one says nothing about this one...
                            form.clearErrors();
                            form.setData('key', event.target.value);
                        }}
                    />
                )}
            </Field>
            {leftBehind && (
                <p role="alert" className="text-body-sm text-destructive">
                    {leftBehind}
                </p>
            )}
            <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Checking' : 'Save'}
                </Button>
                {leftBehind && (
                    <Button
                        type="button"
                        variant="destructive"
                        disabled={processing}
                        onClick={() => save(true)}
                    >
                        Forget these computers and use this key
                    </Button>
                )}
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}
