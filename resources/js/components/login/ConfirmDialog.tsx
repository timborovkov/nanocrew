import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import SsoLogin from '@/components/login/SsoLogin';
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
    /** Someone who came with single sign-on has none. */
    hasPassword: boolean;
    /** Where they log in with single sign-on, if they do. */
    provider?: string;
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
                {props.hasPassword ? (
                    <Confirm onClose={onClose} {...props} />
                ) : (
                    <ConfirmElsewhere onClose={onClose} {...props} />
                )}
            </DialogContent>
        </Dialog>
    );
}

function Header() {
    return (
        <DialogHeader>
            <DialogTitle>Is it you?</DialogTitle>
            <DialogDescription>
                This changes how people log in, so show that it’s you first. That counts for ten
                minutes.
            </DialogDescription>
        </DialogHeader>
    );
}

function WithPasskey({ label, onConfirmed }: { label: string; onConfirmed: () => void }) {
    const { start, busy, error } = usePasskey<PasskeyRequest>(`${URL}/passkey`);

    return (
        <div className="space-y-2">
            <Button
                type="button"
                variant="secondary"
                disabled={busy}
                onClick={() => start({ respond: askForPasskey, onSuccess: onConfirmed })}
            >
                {label}
            </Button>
            <Problem text={error} />
        </div>
    );
}

/** For someone without a password. */
function ConfirmElsewhere({ provider, hasPasskey, onClose, onConfirmed }: Omit<Props, 'open'>) {
    return (
        <div className="space-y-4">
            <Header />
            {hasPasskey && <WithPasskey label="Use a passkey" onConfirmed={onConfirmed} />}
            {provider && (
                <>
                    <p className="text-body wrap-anywhere">
                        Log in with {provider} again. You come back to Settings, under Login, and
                        can do this then.
                    </p>
                    <SsoLogin
                        label={`Log in with ${provider}`}
                        action={`${URL}/sso`}
                        size="default"
                    />
                </>
            )}
            {!provider && !hasPasskey && (
                <p className="text-body">
                    You have no password or passkey to do that with. Ask whoever runs this server
                    for a new password.
                </p>
            )}
            <DialogFooter>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </DialogFooter>
        </div>
    );
}

function Confirm({ hasPasskey, onClose, onConfirmed }: Omit<Props, 'open'>) {
    const form = useForm({ password: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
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
            <Header />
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
            {hasPasskey && <WithPasskey label="Use a passkey instead" onConfirmed={onConfirmed} />}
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
