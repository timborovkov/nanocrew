import { useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { CHATGPT_USAGE } from '@/lib/providers';
import type { Connection } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    /** The one to sign in to again, or nothing to add one. */
    connection?: Connection;
    onClose: () => void;
}

/** Connects someone's ChatGPT plan. */
export default function ChatGptSignIn({ connection, onClose }: Props) {
    const { chatGptReturnsHere } = usePage<{ chatGptReturnsHere: boolean }>().props;
    const [pasting, setPasting] = useState(!chatGptReturnsHere);
    const url = connection
        ? `/settings/chatgpt/sign-in?connection=${connection.id}`
        : '/settings/chatgpt/sign-in';

    return (
        <div className="space-y-4 rounded-xl border p-4">
            <h3 className="text-body font-medium">
                {connection ? 'Sign in to ChatGPT again' : 'Use your ChatGPT plan'}
            </h3>
            <p className="text-body-sm text-muted-foreground">
                Your nanos can think with the usage in your Go, Plus, Pro or Business plan, also
                while you’re away. You can set a limit for Nanocrew in{' '}
                <a
                    href={CHATGPT_USAGE}
                    target="_blank"
                    rel="noreferrer"
                    className="underline underline-offset-4 hover:text-foreground"
                >
                    ChatGPT’s settings
                </a>
                .
            </p>
            {pasting ? (
                <PasteAddress url={url} onClose={onClose} />
            ) : (
                <div className="flex flex-wrap gap-2">
                    <a href={url} className={buttonVariants()}>
                        Continue with ChatGPT
                    </a>
                    <Button type="button" variant="ghost" onClick={() => setPasting(true)}>
                        It didn’t bring me back
                    </Button>
                    <Button type="button" variant="ghost" onClick={onClose}>
                        Cancel
                    </Button>
                </div>
            )}
        </div>
    );
}

/** For when ChatGPT can't send people back, such as to a Nanocrew on another machine. */
function PasteAddress({ url, onClose }: { url: string; onClose: () => void }) {
    const { data, setData, post, processing, errors } = useForm({ address: '' });

    function submit(event: FormEvent) {
        event.preventDefault();
        post('/settings/chatgpt/sign-in', { preserveScroll: true, onSuccess: onClose });
    }

    return (
        <form onSubmit={submit} className="space-y-4">
            <a
                href={url}
                target="_blank"
                rel="noreferrer"
                className={cn(buttonVariants({ variant: 'outline' }))}
            >
                Continue with ChatGPT
            </a>
            <Field
                label="Address you ended up at"
                hint="After you sign in, your browser opens a page that can’t load. That’s expected. Copy its whole address and paste it here."
                error={errors.address}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.address}
                        autoComplete="off"
                        spellCheck={false}
                        placeholder="http://127.0.0.1:1455/auth/callback?…"
                        maxLength={4000}
                        required
                        onChange={(event) => setData('address', event.target.value)}
                    />
                )}
            </Field>
            <div className="flex gap-2">
                <Button type="submit" disabled={processing}>
                    {processing ? 'Checking' : 'Connect'}
                </Button>
                <Button type="button" variant="ghost" onClick={onClose}>
                    Cancel
                </Button>
            </div>
        </form>
    );
}
