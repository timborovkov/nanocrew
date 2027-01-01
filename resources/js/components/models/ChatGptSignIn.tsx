import { useForm, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import type { ChangeEvent } from 'react';
import { flushSync } from 'react-dom';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { isReturnAddress } from '@/lib/chatgpt';
import { CHATGPT_USAGE } from '@/lib/providers';
import type { Connection } from '@/lib/types';
import { cn } from '@/lib/utils';
import { takeFocus } from '@/lib/focus';

interface Props {
    /** The one to sign in to again, or nothing to add one. */
    connection?: Connection;
    onClose: () => void;
}

/** Connects someone's ChatGPT plan. */
export default function ChatGptSignIn({ connection, onClose }: Props) {
    const { props, component } = usePage<{ chatGptReturnsHere: boolean }>();
    const { chatGptReturnsHere } = props;
    const [pasting, setPasting] = useState(!chatGptReturnsHere);
    const query = new URLSearchParams({
        ...(connection && { connection: String(connection.id) }),
        // A new tab doesn't say where it was opened...
        ...(component === 'Welcome' && { welcome: 'true' }),
    });
    const url = `/settings/chatgpt/sign-in?${query}`;

    return (
        <section
            ref={takeFocus}
            tabIndex={-1}
            aria-labelledby="chatgpt"
            className="space-y-4 rounded-xl border p-4 outline-none"
        >
            <h3 id="chatgpt" className="text-body font-medium">
                {connection ? 'Sign in to ChatGPT again' : 'Use your ChatGPT plan'}
            </h3>
            <p className="text-body-sm text-muted-foreground">
                Your nanos can think with the usage in your Go, Plus, Pro or Business plan, also
                while you’re away. You can set a limit for Nanocrew in{' '}
                <a
                    href={CHATGPT_USAGE}
                    target="_blank"
                    rel="noreferrer"
                    className="text-link hover:underline"
                >
                    ChatGPT’s settings
                </a>
                .
            </p>
            {pasting ? (
                <PasteAddress url={url} returnsHere={chatGptReturnsHere} onClose={onClose} />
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
        </section>
    );
}

interface PasteProps {
    url: string;
    /** Whether ChatGPT could have come back by itself, and they've been there already. */
    returnsHere: boolean;
    onClose: () => void;
}

/** For when ChatGPT can't send people back, such as to a Nanocrew on another machine. */
function PasteAddress({ url, returnsHere, onClose }: PasteProps) {
    const { data, setData, post, processing, errors, transform } = useForm({ address: '' });
    const [asking, setAsking] = useState(returnsHere);
    const input = useRef<HTMLInputElement>(null);

    useEffect(() => {
        // They come back from the other tab with the address copied, which replaces an older one...
        const onReturn = () => {
            input.current?.focus();
            input.current?.select();
        };

        window.addEventListener('focus', onReturn);

        return () => window.removeEventListener('focus', onReturn);
    }, []);

    function connect(address: string) {
        transform(() => ({ address }));
        post('/settings/chatgpt/sign-in', {
            preserveScroll: true,
            onSuccess: onClose,
            onError: () => input.current?.select(),
        });
    }

    function change({ target, nativeEvent }: ChangeEvent<HTMLInputElement>) {
        const isPasted =
            nativeEvent instanceof InputEvent && nativeEvent.inputType === 'insertFromPaste';

        setData('address', target.value);

        if (isPasted && !processing && isReturnAddress(target.value)) {
            connect(target.value);
        }
    }

    return (
        <form
            className="space-y-4"
            onSubmit={(event) => {
                event.preventDefault();
                connect(data.address);
            }}
        >
            {!returnsHere && (
                <p className="text-body-sm text-muted-foreground">
                    OpenAI only sends you back to your own computer, and this Nanocrew runs
                    elsewhere. So the page after you sign in won’t load. Copy its address and come
                    back here.
                </p>
            )}
            <div className="flex flex-wrap gap-2">
                <a
                    href={url}
                    target="_blank"
                    rel="noreferrer"
                    className={cn(buttonVariants({ variant: asking ? 'outline' : 'default' }))}
                    onClick={() => setAsking(true)}
                >
                    Continue with ChatGPT
                </a>
                {!asking && (
                    <>
                        <Button
                            variant="ghost"
                            onClick={() => {
                                flushSync(() => setAsking(true));
                                input.current?.focus();
                            }}
                        >
                            I have the address
                        </Button>
                        <Button variant="ghost" onClick={onClose}>
                            Cancel
                        </Button>
                    </>
                )}
            </div>
            {asking && (
                <>
                    <Field
                        label="Address you ended up at"
                        hint="The page that can’t load has it. Copy all of it and paste it here."
                        error={errors.address}
                    >
                        {(control) => (
                            <Input
                                {...control}
                                ref={input}
                                value={data.address}
                                autoComplete="off"
                                spellCheck={false}
                                placeholder="http://127.0.0.1:1455/auth/callback?…"
                                maxLength={4000}
                                required
                                onChange={change}
                            />
                        )}
                    </Field>
                    <div className="flex gap-2">
                        <Button type="submit" disabled={processing}>
                            {processing ? 'Checking' : 'Connect'}
                        </Button>
                        <Button variant="ghost" onClick={onClose}>
                            Cancel
                        </Button>
                    </div>
                </>
            )}
        </form>
    );
}
