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
const WHY =
    'This changes how people log in, so show that it’s you first. That counts for ten minutes.';

interface Props {
    open: boolean;
    /** Where they show it. That says what it counts for. */
    url?: string;
    /** Why they have to. */
    why?: string;
    /** Where someone without a password is after they logged in again. */
    comesBackTo?: string;
    /** Someone who came with single sign-on has none. */
    hasPassword: boolean;
    /** Where they log in with single sign-on, if they do. */
    provider?: string;
    /** Whether they have a passkey that works here. */
    hasPasskey: boolean;
    onClose: () => void;
    onConfirmed: () => void;
}

/** Asks someone to show that it's still them, before something that being logged in isn't enough for. */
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

function Header({ why = WHY }: Pick<Props, 'why'>) {
    return (
        <DialogHeader>
            <DialogTitle>Is it you?</DialogTitle>
            <DialogDescription>{why}</DialogDescription>
        </DialogHeader>
    );
}

interface PasskeyProps {
    label: string;
    url: string;
    onConfirmed: () => void;
}

function WithPasskey({ label, url, onConfirmed }: PasskeyProps) {
    const { start, busy, error } = usePasskey<PasskeyRequest>(`${url}/passkey`);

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
function ConfirmElsewhere({
    url = URL,
    why,
    comesBackTo = 'Settings, under Login',
    provider,
    hasPasskey,
    onClose,
    onConfirmed,
}: Omit<Props, 'open'>) {
    return (
        <div className="space-y-4">
            <Header why={why} />
            {hasPasskey && (
                <WithPasskey label="Use a passkey" url={url} onConfirmed={onConfirmed} />
            )}
            {provider && (
                <>
                    <p className="text-body wrap-anywhere">
                        Log in with {provider} again. You come back to {comesBackTo}, and can do
                        this then.
                    </p>
                    <SsoLogin
                        label={`Log in with ${provider}`}
                        action={`${url}/sso`}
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

function Confirm({ url = URL, why, hasPasskey, onClose, onConfirmed }: Omit<Props, 'open'>) {
    const form = useForm({ password: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(url, {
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
            <Header why={why} />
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
                <WithPasskey label="Use a passkey instead" url={url} onConfirmed={onConfirmed} />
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
