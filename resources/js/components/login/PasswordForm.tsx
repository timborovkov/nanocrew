import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { orSay } from '@/lib/saves';
import { withConfirm } from '@/lib/with-confirm';

interface Props {
    /** Someone who came with single sign-on has none yet. */
    isFirst: boolean;
    /** Have them show that it's them, and then do this. */
    confirm: (then: () => void) => void;
}

export default function PasswordForm({ isFirst, confirm }: Props) {
    const form = useForm({ password: '', password_confirmation: '' });
    const [failure, setFailure] = useState<string>();

    function save() {
        withConfirm(confirm, (ask) => {
            setFailure(undefined);
            form.put('/settings/login/password', {
                preserveScroll: true,
                preserveState: true,
                ...orSay(setFailure),
                onSuccess: () => form.reset(),
                onError: (errors) => {
                    if ('confirm' in errors) {
                        ask();
                    }
                },
            });
        });
    }

    function submit(event: FormEvent) {
        event.preventDefault();
        save();
    }

    return (
        <section aria-labelledby="password">
            <h2 id="password" className="mb-1 text-heading3 font-medium">
                Password
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                {isFirst
                    ? 'You have none. With one, you can still log in if single sign-on is turned off. Setting it also logs you out everywhere else.'
                    : 'Changing it also logs you out everywhere else.'}
            </p>
            <form onSubmit={submit} className="space-y-4">
                <Field label="New password" error={form.errors.password}>
                    {(control) => (
                        <Input
                            {...control}
                            type="password"
                            autoComplete="new-password"
                            value={form.data.password}
                            required
                            onChange={(event) => form.setData('password', event.target.value)}
                        />
                    )}
                </Field>
                <Field label="New password again">
                    {(control) => (
                        <Input
                            {...control}
                            type="password"
                            autoComplete="new-password"
                            value={form.data.password_confirmation}
                            required
                            onChange={(event) =>
                                form.setData('password_confirmation', event.target.value)
                            }
                        />
                    )}
                </Field>
                <div className="flex items-center gap-3">
                    <Button type="submit" disabled={form.processing}>
                        {isFirst ? 'Set password' : 'Change password'}
                    </Button>
                    <p role="status" className="text-body-sm text-muted-foreground">
                        {form.recentlySuccessful ? 'Saved' : ''}
                    </p>
                </div>
            </form>
            <Problem text={failure} className="mt-2" />
        </section>
    );
}
