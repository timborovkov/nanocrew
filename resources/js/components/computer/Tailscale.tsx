import type { VisitOptions } from '@inertiajs/core';
import { router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Field from '@/components/Field';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { aboutTailnet } from '@/lib/tailnet';
import type { Nano, Tailnet } from '@/lib/types';

interface Props {
    nano: Nano;
    tailnet: Tailnet;
    disabled: boolean;
    visit: VisitOptions;
}

/** Connects a nano’s computer to its owner’s own network, or takes it out again. */
export default function Tailscale({ nano, tailnet, disabled, visit }: Props) {
    const { state } = tailnet;

    return (
        <section className="space-y-2" aria-label="Tailscale">
            <div role="status">
                <p className="text-body font-medium">Tailscale</p>
                <p className="text-label wrap-anywhere text-muted-foreground">
                    {aboutTailnet(tailnet, nano.name)}
                </p>
            </div>
            <div className="flex flex-wrap gap-2">
                {(state === 'off' || state === 'lost') && (
                    <Connect nano={nano} disabled={disabled} />
                )}
                {state !== 'off' && (
                    <ConfirmButton
                        label="Disconnect"
                        title="Disconnect from Tailscale?"
                        action="Disconnect"
                        variant="outline"
                        size="sm"
                        disabled={disabled}
                        onConfirm={() => router.delete(`/nanos/${nano.id}/tailnet`, visit)}
                    >
                        {nano.name} can’t get to your machines any more. To connect it again, you
                        need a new key.
                    </ConfirmButton>
                )}
            </div>
        </section>
    );
}

function Connect({ nano, disabled }: { nano: Nano; disabled: boolean }) {
    const [open, setOpen] = useState(false);

    return (
        <Dialog open={open} onOpenChange={setOpen}>
            <DialogTrigger render={<Button variant="outline" size="sm" disabled={disabled} />}>
                Connect
            </DialogTrigger>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle className="break-words">
                        Connect {nano.name} to your Tailscale network
                    </DialogTitle>
                    <DialogDescription>
                        Its commands can then get to the machines you choose, for example with SSH.
                    </DialogDescription>
                </DialogHeader>
                <KeyForm nano={nano} onDone={() => setOpen(false)} />
            </DialogContent>
        </Dialog>
    );
}

function KeyForm({ nano, onDone }: { nano: Nano; onDone: () => void }) {
    const { isShared } = usePage<{ isShared: boolean }>().props;
    const form = useForm({ key: '' });
    // What’s wrong with the computer comes under its own name...
    const { key: problem, computer } = form.errors as Record<string, string | undefined>;

    function submit(event: FormEvent) {
        event.preventDefault();
        form.put(`/nanos/${nano.id}/tailnet`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onDone,
        });
    }

    return (
        <form onSubmit={submit} className="space-y-4">
            <ol className="list-decimal space-y-2 pl-5">
                <li>
                    In Tailscale’s{' '}
                    <Out href="https://login.tailscale.com/admin/acls">access rules</Out>, add a tag
                    such as <code>tag:nano</code>, and say which machines it may reach. Many
                    networks let every device reach every other, so check that rule too.
                </li>
                <li>
                    Make an{' '}
                    <Out href="https://login.tailscale.com/admin/settings/keys">auth key</Out> with
                    that tag. It only has to work once.
                </li>
            </ol>
            <Field label="Auth key" hint="Used now, and never saved." error={problem}>
                {(control) => (
                    <Input
                        {...control}
                        type="password"
                        value={form.data.key}
                        autoComplete="off"
                        spellCheck={false}
                        maxLength={500}
                        placeholder="tskey-auth-…"
                        required
                        onChange={(event) => {
                            form.clearErrors();
                            form.setData('key', event.target.value);
                        }}
                    />
                )}
            </Field>
            <p className="text-body-sm text-muted-foreground">
                On Never ask, nothing asks you before {nano.name} does something on those machines.
                {isShared && ' Everyone in the space can use the connection through it.'}
            </p>
            <Problem text={computer} />
            <Button type="submit" disabled={form.processing}>
                {form.processing ? 'Connecting' : 'Connect'}
            </Button>
        </form>
    );
}

function Out({ href, children }: { href: string; children: string }) {
    return (
        <a href={href} target="_blank" rel="noreferrer" className="text-link hover:underline">
            {children}
        </a>
    );
}
