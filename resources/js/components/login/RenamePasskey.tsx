import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogFooter,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { ifOffline } from '@/lib/saves';
import type { SavedPasskey } from '@/lib/types';

const MAX_LENGTH = 60;

export default function RenamePasskey({ passkey }: { passkey: SavedPasskey }) {
    const [open, setOpen] = useState(false);
    const form = useForm({ name: passkey.name });

    function change(next: boolean) {
        setOpen(next);
        form.setData('name', passkey.name);
        form.clearErrors();
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch(`/settings/passkeys/${passkey.id}`, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline((reason) => form.setError('name', reason)),
            onSuccess: () => setOpen(false),
        });
    }

    return (
        <Dialog open={open} onOpenChange={change}>
            <DialogTrigger
                render={
                    <Button variant="secondary" size="sm" aria-label={`Rename ${passkey.name}`} />
                }
            >
                Rename
            </DialogTrigger>
            <DialogContent>
                <form onSubmit={submit} className="space-y-4">
                    <DialogHeader>
                        <DialogTitle>Rename this passkey</DialogTitle>
                    </DialogHeader>
                    <Field label="Name" error={form.errors.name}>
                        {(control) => (
                            <Input
                                {...control}
                                value={form.data.name}
                                maxLength={MAX_LENGTH}
                                autoComplete="off"
                                required
                                onChange={(event) => form.setData('name', event.target.value)}
                            />
                        )}
                    </Field>
                    <DialogFooter>
                        <Button type="button" variant="ghost" onClick={() => change(false)}>
                            Cancel
                        </Button>
                        <Button type="submit" disabled={form.processing}>
                            Save
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
