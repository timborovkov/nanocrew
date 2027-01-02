import { Head, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import EndNote from '@/components/connections/EndNote';
import GitAccess from '@/components/connections/GitAccess';
import ServerAccess from '@/components/connections/ServerAccess';
import ServerTools from '@/components/connections/ServerTools';
import SignInAgain from '@/components/connections/SignInAgain';
import BackTo from '@/components/settings/BackTo';
import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { toolCount } from '@/lib/connections';
import type { Registrar } from '@/lib/registrars';
import type { Server, ServerTool } from '@/lib/types';

interface Props {
    server: Server;
    tools: ServerTool[];
    redirectAddress: string;
    /** The company it's from, if that only lets in registered apps. */
    registrar: Registrar | null;
    /** Whether nobody else has an account here. */
    isAlone: boolean;
    /** Where to get a new key for it. */
    keyPage: string | null;
}

export default function Connection({ server, tools, ...signIn }: Props) {
    return (
        <div className="space-y-8">
            <Head title={server.name} />
            <section aria-label={server.name} className="space-y-4">
                <BackTo href="/settings/connections" label="Apps" />
                <Name key={server.name} server={server} />
                <p className="text-body-sm break-all text-muted-foreground">
                    {server.sign_in === 'managed' && 'Through Composio, at '}
                    {server.address}
                </p>
                {server.kind === 'api' && <Described address={server.description_address} />}
                <Actions server={server} signIn={signIn} />
            </section>
            {server.on_computers !== null && <GitAccess server={server} />}
            <ServerAccess server={server} />
            <ServerTools serverId={server.id} tools={tools} />
        </div>
    );
}

/** Where the tools of an API come from. */
function Described({ address }: { address: string | null }) {
    return (
        <p className="text-body-sm wrap-anywhere text-muted-foreground">{describedText(address)}</p>
    );
}

function describedText(address: string | null): string {
    if (!address) {
        return 'Its tools come from a description you pasted. If that changes, add the API again.';
    }

    // As in `services::apps::own_description`...
    return address.startsWith('nanocrew:')
        ? 'It has the tools that Nanocrew brings along for a key. Signing in with your account can give you more.'
        : `Its tools come from the description at ${address}`;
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

interface ActionsProps {
    server: Server;
    signIn: Omit<Props, 'server' | 'tools'>;
}

function Actions({ server, signIn }: ActionsProps) {
    const test = useForm<{ check?: string }>({});
    const isApi = server.kind === 'api';
    const problem = test.errors.check ?? server.problem;

    return (
        <div className="space-y-3">
            <p
                role="status"
                className={`text-body ${problem ? 'text-destructive' : 'text-muted-foreground'}`}
            >
                {problem ??
                    (test.wasSuccessful
                        ? testedText(server)
                        : `Connected, with ${toolCount(server.tools)}.`)}
                {server.failing && !problem && (
                    <span className="text-warning"> Its key keeps failing.</span>
                )}
                {server.end && !problem && (
                    <>
                        {' '}
                        <EndNote
                            end={server.end}
                            of={server.sign_in === 'token' ? 'Its token' : 'Its key'}
                        />
                        .
                    </>
                )}
            </p>
            <div className="flex flex-wrap gap-2">
                {(!isApi || server.description_address) && (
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
                        {checkLabel(isApi, test.processing)}
                    </Button>
                )}
                {server.sign_in !== 'none' && <SignInAgain server={server} {...signIn} />}
                <Remove server={server} />
            </div>
        </div>
    );
}

function testedText({ kind, tools }: Server): string {
    return kind === 'api'
        ? `Its description makes ${toolCount(tools)}.`
        : `It works, and has ${toolCount(tools)}.`;
}

function checkLabel(isApi: boolean, busy: boolean): string {
    if (isApi) {
        return busy ? 'Reading' : 'Read its description again';
    }

    return busy ? 'Testing' : 'Test';
}

function Remove({ server }: { server: Server }) {
    return (
        <ConfirmButton
            label="Remove"
            title={`Remove ${server.name}?`}
            action="Remove"
            onConfirm={() => router.delete(`/settings/connections/${server.id}`)}
        >
            Your nanos lose its tools, and what you signed in with is deleted here.
            {server.sign_in === 'managed' &&
                ' Composio is told to end the sign-in and forget it too.'}
            {(server.sign_in === 'token' || server.sign_in === 'header') &&
                ' To stop it from working anywhere, also delete it at the service.'}
        </ConfirmButton>
    );
}
