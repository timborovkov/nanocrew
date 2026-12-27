import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import NanoChoice from '@/components/connections/NanoChoice';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import type { SavedCard } from '@/lib/payments';
import { ifOffline } from '@/lib/saves';

interface Props {
    /** Nothing for a new one. */
    card?: SavedCard;
    onClose: () => void;
}

/** Adds a payment card, or changes a saved one. */
export default function CardDialog({ card, onClose }: Props) {
    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>{card ? 'Change card' : 'New card'}</DialogTitle>
                    <DialogDescription>
                        You say yes to every payment. You can’t look at the number here later, and
                        the security code isn’t saved: you enter it when you pay.
                    </DialogDescription>
                </DialogHeader>
                <CardForm card={card} onSaved={onClose} />
            </DialogContent>
        </Dialog>
    );
}

function CardForm({ card, onSaved }: { card?: SavedCard; onSaved: () => void }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, transform, post, put, processing, errors } = useForm({
        name: card?.name ?? '',
        number: '',
        expiry: '',
        holder: '',
        all_nanos: card?.all_nanos ?? true,
        nano_ids: card?.nano_ids ?? [],
    });
    // Another number is another card, so nothing of the old one goes with it...
    const isOther = !card || data.number.trim() !== '';

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        transform((form) => ({
            ...form,
            number: form.number.trim() || null,
            expiry: form.expiry.trim() || null,
            holder: form.holder.trim() || null,
        }));

        const options = { preserveScroll: true, ...ifOffline(setOffline), onSuccess: onSaved };

        if (card) {
            put(`/settings/payment-cards/${card.id}`, options);
        } else {
            post('/settings/payment-cards', options);
        }
    }

    return (
        <form onSubmit={save} className="space-y-4">
            <Field
                label="What you call it"
                hint="Your nanos see this, with the brand and the last four digits."
                error={errors.name}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.name}
                        autoComplete="off"
                        placeholder="Shopping"
                        maxLength={60}
                        required
                        onChange={(event) => setData('name', event.target.value)}
                    />
                )}
            </Field>
            <SecretField
                label="Card number"
                value={data.number}
                error={errors.number}
                saved={card !== undefined}
                required={!card}
                maxLength={40}
                onChange={(number) => setData('number', number)}
            />
            <Field label="Expires" error={errors.expiry} saved={!isOther}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.expiry}
                        autoComplete="off"
                        placeholder={isOther ? 'MM/YY' : '••/••'}
                        maxLength={10}
                        required={isOther}
                        onChange={(event) => setData('expiry', event.target.value)}
                    />
                )}
            </Field>
            <Field label="Name on the card" error={errors.holder} saved={!isOther}>
                {(control) => (
                    <Input
                        {...control}
                        value={data.holder}
                        autoComplete="off"
                        placeholder={isOther ? undefined : '•'.repeat(12)}
                        spellCheck={false}
                        maxLength={100}
                        required={isOther}
                        onChange={(event) => setData('holder', event.target.value)}
                    />
                )}
            </Field>
            <fieldset className="space-y-2">
                <legend className="mb-2 text-body font-medium">Who may use it</legend>
                <NanoChoice
                    access={{ all_nanos: data.all_nanos, nano_ids: data.nano_ids }}
                    onChange={(access) => setData({ ...data, ...access })}
                />
            </fieldset>
            <Problem text={offline} />
            <DialogFooter>
                <Button type="submit" disabled={processing}>
                    Save
                </Button>
            </DialogFooter>
        </form>
    );
}
