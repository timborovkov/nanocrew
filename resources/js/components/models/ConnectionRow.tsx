import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';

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
import { Button } from '@/components/ui/button';
import type { Connection } from '@/lib/types';

/** One connected provider, with what you can do to it. */
export default function ConnectionRow({ connection }: { connection: Connection }) {
    const [editing, setEditing] = useState(false);
    const test = useForm({ address: '', key: '' });
    const problem = test.errors.key ?? test.errors.address;

    if (editing) {
        return (
            <li>
                <ConnectionForm
                    provider={connection.provider}
                    connection={connection}
                    onClose={() => setEditing(false)}
                />
            </li>
        );
    }

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-xl border p-3 pl-4">
            <div className="min-w-40 flex-1">
                <p className="truncate text-body font-medium">{connection.label}</p>
                <p className="text-body-sm text-muted-foreground">{keyText(connection)}</p>
            </div>
            <div className="flex gap-1">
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
                <Button variant="ghost" size="sm" onClick={() => setEditing(true)}>
                    {connection.provider === 'compatible' ? 'Change' : 'Replace key'}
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
                        This deletes the saved key. Nanos that use it go back to the default model.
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

function keyText({ has_key, key_hint, checked }: Connection): string {
    if (!has_key) {
        return 'No key';
    }

    const text = key_hint ? `Key ending in ${key_hint}` : 'Key saved';

    return checked ? text : `${text}, not checked`;
}
