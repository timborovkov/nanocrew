import { useForm, useHttp, usePage } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import CopyLine from '@/components/CopyLine';
import Field from '@/components/Field';
import NanoSelect from '@/components/messaging/NanoSelect';
import type { Mailbox, MailCode } from '@/components/messaging/types';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ifOffline } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

interface Offered {
    code: string;
}

/**
 * Link an address in two steps: mail a code from it, then type the one that comes back.
 *
 * Together they show that someone can both write from there and read what arrives. The first code only ever
 * comes back from the request that makes it.
 */
export default function LinkEmail({ mailbox, code }: { mailbox: Mailbox; code: MailCode | null }) {
    const { crew } = usePage<SharedProps>().props;
    const { data, setData, post, processing, response } = useHttp<
        { nano_id: number | null },
        Offered
    >({ nano_id: crew[0]?.id ?? null });
    const [error, setError] = useState<string>();

    if (crew.length === 0) {
        return <p className="text-body">Hire a nano first, so there’s someone to answer.</p>;
    }

    function offer() {
        setError(undefined);
        post('/settings/messaging/address/code').catch(() =>
            setError('That didn’t work. Check your connection and try again.'),
        );
    }

    return (
        <div className="space-y-4 rounded-xl border p-4">
            {code?.address && <TypeCode address={code.address} />}
            {!code?.address && (
                <NanoSelect
                    crew={crew}
                    nanoId={data.nano_id}
                    onPick={(nano_id) => setData('nano_id', nano_id)}
                />
            )}
            {code && !code.address && <SendCode mailbox={mailbox} code={response?.code} />}
            {code?.problem && (
                <p role="status" className="text-body-sm wrap-anywhere text-warning">
                    Your mail came, but the address wasn’t linked. {code.problem}
                </p>
            )}
            <Button
                variant={code ? 'outline' : 'default'}
                disabled={processing || data.nano_id === null}
                onClick={offer}
            >
                {offerLabel(code)}
            </Button>
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </div>
    );
}

function offerLabel(code: MailCode | null) {
    if (!code) {
        return 'Get a code';
    }

    return code.address ? 'Start again' : 'Get a new code';
}

/** The first step. After a reload nobody can read the code any more. */
function SendCode({ mailbox, code }: { mailbox: Mailbox; code?: string }) {
    if (!code) {
        return (
            <p className="text-body-sm text-muted-foreground">
                Still waiting for the mail with your code. If you’ve lost the code, get a new one.
            </p>
        );
    }

    return (
        <div role="status" className="space-y-3 text-body">
            <p>
                <a
                    href={`mailto:${mailbox.address}?subject=${code}`}
                    className="font-medium text-link hover:underline"
                >
                    Write a mail with this code
                </a>{' '}
                from the address you want to link. Or write it yourself, with the code as its
                subject:
            </p>
            <CopyLine label="To" text={mailbox.address} />
            <CopyLine label="Subject" text={code} />
            <p className="text-body-sm text-muted-foreground">
                It works once, for 30 minutes. This page goes on by itself once the mail is here.
            </p>
        </div>
    );
}

/** The second step. */
function TypeCode({ address }: { address: string }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, post, processing, errors } = useForm({ code: '' });

    function link(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        post('/settings/messaging/address', {
            preserveScroll: true,
            ...ifOffline(setOffline),
        });
    }

    return (
        <form onSubmit={link} className="space-y-4">
            <Field
                label="Code"
                hint={`We sent one to ${address}. It can take a minute, or be in the spam folder.`}
                error={errors.code ?? offline}
            >
                {(control) => (
                    <Input
                        {...control}
                        value={data.code}
                        autoComplete="one-time-code"
                        autoCapitalize="characters"
                        spellCheck={false}
                        maxLength={100}
                        required
                        onChange={(event) => setData('code', event.target.value)}
                    />
                )}
            </Field>
            <Button type="submit" disabled={processing}>
                Link this address
            </Button>
        </form>
    );
}
