import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';

import EndNote from '@/components/connections/EndNote';
import ChatGptSignIn from '@/components/models/ChatGptSignIn';
import ConnectionForm from '@/components/models/ConnectionForm';
import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { CHATGPT_USAGE } from '@/lib/providers';
import type { Connection, Provider } from '@/lib/types';
import { replace } from '@/lib/focus';

const EDIT: Partial<Record<Provider, string>> = {
    compatible: 'Change',
    chat_gpt: 'Sign in again',
};

/** What it's called, and how its key is. */
function About({ connection }: { connection: Connection }) {
    return (
        <>
            <p className="flex items-center gap-2 text-body font-medium">
                <span className="truncate">{connection.label}</span>
                {connection.ended && <Badge variant="destructive">Stopped working</Badge>}
            </p>
            <p className="text-body-sm text-muted-foreground">
                {keyText(connection)}
                {connection.failing && !connection.ended && (
                    <>
                        {' · '}
                        <span className="text-warning">Keeps failing</span>
                    </>
                )}
                {connection.end && !connection.ended && (
                    <>
                        {' · '}
                        <EndNote end={connection.end} />
                    </>
                )}
            </p>
        </>
    );
}

/** One connected provider, with what you can do to it. */
export default function ConnectionRow({ connection }: { connection: Connection }) {
    const [editing, setEditing] = useState(false);
    const test = useForm({ address: '', key: '' });
    const isChatGpt = connection.provider === 'chat_gpt';
    const problem = test.errors.key ?? test.errors.address;
    const editId = `edit-connection-${connection.id}`;

    function stopEditing() {
        replace(
            () => setEditing(false),
            () => document.getElementById(editId),
        );
    }

    if (editing) {
        return (
            <li>
                {isChatGpt ? (
                    <ChatGptSignIn connection={connection} onClose={stopEditing} />
                ) : (
                    <ConnectionForm
                        provider={connection.provider}
                        connection={connection}
                        onClose={stopEditing}
                    />
                )}
            </li>
        );
    }

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border p-3 pl-4">
            <div className="min-w-40 flex-1">
                <About connection={connection} />
            </div>
            <div className="flex flex-wrap gap-1 max-sm:-ml-2.5">
                {isChatGpt && (
                    <a
                        href={CHATGPT_USAGE}
                        target="_blank"
                        rel="noreferrer"
                        className={buttonVariants({ variant: 'ghost', size: 'sm' })}
                    >
                        Manage usage
                    </a>
                )}
                <Button
                    variant="ghost"
                    size="sm"
                    disabled={test.processing}
                    onClick={() =>
                        test.post(`/settings/models/${connection.id}/test`, {
                            preserveScroll: true,
                            preserveState: true,
                        })
                    }
                >
                    {test.processing ? 'Testing' : 'Test'}
                </Button>
                <Button
                    id={editId}
                    variant={connection.ended ? 'outline' : 'ghost'}
                    size="sm"
                    onClick={() => setEditing(true)}
                >
                    {EDIT[connection.provider] ?? 'Replace key'}
                </Button>
                <RemoveConnection connection={connection} />
            </div>
            <p
                role="status"
                className={`w-full text-body-sm empty:hidden ${problem ? 'text-destructive' : 'text-muted-foreground'}`}
            >
                {problem ?? (test.wasSuccessful ? testResult(connection) : '')}
            </p>
        </li>
    );
}

function RemoveConnection({ connection }: { connection: Connection }) {
    return (
        <AlertDialog>
            <AlertDialogTrigger render={<Button variant="destructive-ghost" size="sm" />}>
                Remove
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Remove {connection.label}?</AlertDialogTitle>
                    <AlertDialogDescription>
                        {connection.provider === 'chat_gpt'
                            ? 'This signs Nanocrew out of your ChatGPT account.'
                            : 'This deletes the saved key.'}{' '}
                        Nanos that use it go back to the default model.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() =>
                            router.delete(`/settings/models/${connection.id}`, {
                                preserveScroll: true,
                            })
                        }
                    >
                        Remove
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}

function testResult({ checked, has_key }: Connection): string {
    if (checked) {
        return 'It works. The list of models is up to date.';
    }

    return has_key
        ? 'It connected, but this server doesn’t list its models, so the key couldn’t be checked.'
        : 'It connected, but this server doesn’t list its models. Type a model ID to use one.';
}

function keyText({ provider, has_key, key_hint, checked, ended }: Connection): string {
    if (provider === 'chat_gpt') {
        const account = key_hint ?? 'your account';

        return checked
            ? `Uses the ChatGPT plan of ${account}`
            : `Signed out of ${account}. Sign in again to use it.`;
    }

    if (!has_key) {
        return 'No key';
    }

    const text = key_hint ? `Key ending in ${key_hint}` : 'Key saved';

    if (ended) {
        return `${text}. Your nanos can’t use it until you replace it.`;
    }

    return checked ? text : `${text}, not checked`;
}
