import { useState } from 'react';
import type { FormEvent } from 'react';

import AuthPage from '@/components/AuthPage';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { guestLinkIn } from '@/lib/invites';
import { useTheme } from '@/lib/theme';

/** For a guest whose app on the home screen doesn't know them yet, or not any more. */
export default function PasteLink() {
    const [error, setError] = useState<string>();

    useTheme();

    function open(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        const text = new FormData(event.currentTarget).get('link');
        const link =
            typeof text === 'string' ? guestLinkIn(text, window.location.origin) : undefined;

        if (link) {
            window.location.assign(link);
        } else {
            setError('That isn’t a link for guests. Copy all of it, with what comes after the #.');
        }
    }

    return (
        <AuthPage title="Paste your link">
            <form autoComplete="off" onSubmit={open} className="space-y-4">
                <p className="text-body text-muted-foreground">
                    This app doesn’t know you yet. Paste the link you were sent. If it doesn’t work
                    any more, ask for a new one.
                </p>
                <Field label="Link" error={error}>
                    {(control) => <Input {...control} name="link" type="url" required />}
                </Field>
                <Button type="submit" className="w-full">
                    Open
                </Button>
            </form>
        </AuthPage>
    );
}
