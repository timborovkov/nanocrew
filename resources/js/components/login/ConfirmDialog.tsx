import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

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
import { askForPasskey } from '@/lib/passkeys';
import type { PasskeyRequest } from '@/lib/passkeys';
import { ifOffline } from '@/lib/saves';
import { usePasskey } from '@/lib/use-passkey';

const URL = '/settings/login/confirm';

interface Props {
    open: boolean;
    /** Whether they have a passkey that works here. */
    hasPasskey: boolean;
    onClose: () => void;
    onConfirmed: () => void;
}

/** Asks someone to show that it's still them, before they change how they log in. */
export default function ConfirmDialog({ open, onClose, ...props }: Props) {
    return (
        <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
            <DialogContent>
                <Confirm onClose={onClose} {...props} />
            </DialogContent>
        </Dialog>
    );
}

function Confirm({ hasPasskey, onClose, onConfirmed }: Omit<Props, 'open'>) {
    const form = useForm({ password: '' });
    const passkey = usePasskey<PasskeyRequest>(`${URL}/passkey`);

    function submit(event: FormEvent) {
        event.preventDefault();
        passkey.clear();
        form.post(URL, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline((reason) => form.setError('password', reason)),
            onHttpException: ({ status }) => {
                form.setError(
                    'password',
                    status === 429
                        ? 'That was tried too often. Wait a minute.'
                        : 'That didn’t work. Try again in a moment.',
                );

                return false;
            },
            onSuccess: onConfirmed,
        });
    }

    return (
        <form onSubmit={submit} className="space-y-4">
            <DialogHeader>
                <DialogTitle>Is it you?</DialogTitle>
                <DialogDescription>
                    This changes who can log in as you, so show that it’s you first. That counts for
                    ten minutes.
                </DialogDescription>
            </DialogHeader>
            <Field label="Your password" error={form.errors.password}>
                {(control) => (
                    <Input
                        {...control}
                        type="password"
                        autoComplete="current-password"
                        value={form.data.password}
                        required
                        onChange={(event) => form.setData('password', event.target.value)}
                    />
                )}
            </Field>
            {hasPasskey && (
                <div className="space-y-2">
                    <Button
                        type="button"
                        variant="secondary"
                        disabled={passkey.busy}
                        onClick={() =>
                            passkey.start({ respond: askForPasskey, onSuccess: onConfirmed })
                        }
                    >
                        Use a passkey instead
                    </Button>
                    <Problem text={passkey.error} />
                </div>
            )}
            <DialogFooter>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
                <Button type="submit" disabled={form.processing}>
                    Go on
                </Button>
            </DialogFooter>
        </form>
    );
}
