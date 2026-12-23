import { Head, Link, router, useForm } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';
import type { FormEvent } from 'react';

import ServerAccess from '@/components/connections/ServerAccess';
import ServerTools from '@/components/connections/ServerTools';
import SignInAgain from '@/components/connections/SignInAgain';
import Field from '@/components/Field';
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
import { Input } from '@/components/ui/input';
import { toolCount } from '@/lib/connections';
import type { Server, ServerTool } from '@/lib/types';

interface Props {
    server: Server;
    tools: ServerTool[];
    redirectAddress: string;
}

export default function Connection({ server, tools, redirectAddress }: Props) {
    return (
        <div className="space-y-8">
            <Head title={server.name} />
            <section aria-label={server.name} className="space-y-4">
                <Link
                    href="/settings/connections"
                    className="inline-flex items-center gap-1 text-body-sm text-muted-foreground hover:text-foreground"
                >
                    <ChevronLeftIcon className="size-4" /> Connections
                </Link>
                <Name key={server.name} server={server} />
                <p className="text-body-sm break-all text-muted-foreground">{server.address}</p>
                <Actions server={server} redirectAddress={redirectAddress} />
            </section>
            <ServerAccess server={server} />
            <ServerTools serverId={server.id} tools={tools} />
        </div>
    );
}

function Name({ server }: { server: Server }) {
    const { data, setData, patch, processing, errors, isDirty } = useForm({ name: server.name });

    function submit(event: FormEvent) {
        event.preventDefault();
        patch(`/settings/connections/${server.id}`, { preserveScroll: true });
    }

    return (
        <form onSubmit={submit} className="flex items-end gap-2">
            <div className="flex-1">
                <Field label="Name" error={errors.name}>
                    {(control) => (
                        <Input
                            {...control}
                            value={data.name}
                            autoComplete="off"
                            maxLength={60}
                            required
                            onChange={(event) => setData('name', event.target.value)}
                        />
                    )}
                </Field>
            </div>
            {isDirty && (
                <Button type="submit" disabled={processing}>
                    Rename
                </Button>
            )}
        </form>
    );
}

function Actions({ server, redirectAddress }: { server: Server; redirectAddress: string }) {
    const test = useForm({});

    return (
        <div className="space-y-3">
            <p
                role="status"
                className={`text-body ${server.problem ? 'text-destructive' : 'text-muted-foreground'}`}
            >
                {server.problem ??
                    (test.wasSuccessful
                        ? `It works, and has ${toolCount(server.tools)}.`
                        : `Connected, with ${toolCount(server.tools)}.`)}
            </p>
            <div className="flex flex-wrap gap-2">
                <Button
                    variant="outline"
                    disabled={test.processing}
                    onClick={() =>
                        test.post(`/settings/connections/${server.id}/check`, {
                            preserveScroll: true,
                            preserveState: true,
                        })
                    }
                >
                    {test.processing ? 'Testing' : 'Test'}
                </Button>
                {server.sign_in !== 'none' && (
                    <SignInAgain server={server} redirectAddress={redirectAddress} />
                )}
                <Remove server={server} />
            </div>
        </div>
    );
}

function Remove({ server }: { server: Server }) {
    return (
        <AlertDialog>
            <AlertDialogTrigger render={<Button variant="destructive-ghost" />}>
                Remove
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle>Remove {server.name}?</AlertDialogTitle>
                    <AlertDialogDescription>
                        Your nanos lose its tools, and what you signed in with is deleted here.
                        {(server.sign_in === 'token' || server.sign_in === 'header') &&
                            ' To stop it from working anywhere, also delete it at the service.'}
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant="destructive"
                        onClick={() => router.delete(`/settings/connections/${server.id}`)}
                    >
                        Remove
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
