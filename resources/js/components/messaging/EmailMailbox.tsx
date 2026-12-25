import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { SecretField } from '@/components/connections/SecretFields';
import Field from '@/components/Field';
import type { Mailbox } from '@/components/messaging/types';
import SwitchField from '@/components/SwitchField';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { ifOffline, inBackground } from '@/lib/saves';

const URL = '/settings/messaging/mailbox';

const NEW: Required<Omit<Mailbox, 'reading_problem' | 'sending_problem'>> = {
    address: '',
    imap_host: '',
    imap_port: 993,
    smtp_host: '',
    smtp_port: 465,
    username: '',
    at_home: false,
};

function fieldsOf(mailbox: Mailbox | null) {
    const { address, imap_host, imap_port, smtp_host, smtp_port, username, at_home } = {
        ...NEW,
        ...mailbox,
    };

    return {
        address,
        imap_host,
        imap_port: String(imap_port),
        smtp_host,
        smtp_port: String(smtp_port),
        // Most providers want the address here...
        username: username === address ? '' : username,
        password: '',
        at_home,
    };
}

function Trouble({ what, why }: { what: string; why?: string | null }) {
    return why ? (
        <p role="status" className="mb-4 text-body-sm text-warning">
            {what} mail doesn’t work. {why}
        </p>
    ) : null;
}

/** Only for whoever installed Nanocrew. */
export default function EmailMailbox({ mailbox }: { mailbox: Mailbox | null }) {
    const [offline, setOffline] = useState<string>();
    const { data, setData, transform, put, processing, errors, reset } = useForm(fieldsOf(mailbox));

    function save(event: FormEvent) {
        event.preventDefault();
        setOffline(undefined);
        transform(({ username, password, ...rest }) => ({
            ...rest,
            username: username || null,
            // An empty one keeps the password that's saved...
            password: password || null,
        }));
        put(URL, {
            preserveScroll: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset('password'),
        });
    }

    return (
        <section aria-labelledby="mailbox">
            <h2 id="mailbox" className="mb-1 text-heading3 font-medium">
                Mailbox
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Everyone on this install shares one. Use a mailbox made just for this, at any
                provider that offers IMAP and SMTP. Nothing in it is changed or deleted, and only
                mail that arrives from now on counts. Only you see this part.
            </p>
            <Trouble what="Reading" why={mailbox?.reading_problem} />
            <Trouble what="Sending" why={mailbox?.sending_problem} />
            <form autoComplete="off" onSubmit={save} className="space-y-4">
                <TextField
                    label="Address"
                    type="email"
                    value={data.address}
                    error={errors.address}
                    onChange={(address) => setData('address', address)}
                />
                <div className="grid gap-4 sm:grid-cols-[1fr_7rem]">
                    <TextField
                        label="Incoming server (IMAP)"
                        value={data.imap_host}
                        error={errors.imap_host}
                        onChange={(imap_host) => setData('imap_host', imap_host)}
                    />
                    <TextField
                        label="IMAP port"
                        inputMode="numeric"
                        value={data.imap_port}
                        error={errors.imap_port}
                        onChange={(imap_port) => setData('imap_port', imap_port)}
                    />
                </div>
                <div className="grid gap-4 sm:grid-cols-[1fr_7rem]">
                    <TextField
                        label="Outgoing server (SMTP)"
                        value={data.smtp_host}
                        error={errors.smtp_host}
                        onChange={(smtp_host) => setData('smtp_host', smtp_host)}
                    />
                    <TextField
                        label="SMTP port"
                        inputMode="numeric"
                        value={data.smtp_port}
                        error={errors.smtp_port}
                        onChange={(smtp_port) => setData('smtp_port', smtp_port)}
                    />
                </div>
                <TextField
                    label="User name"
                    hint="Leave it empty if it’s the address."
                    value={data.username}
                    error={errors.username}
                    required={false}
                    onChange={(username) => setData('username', username)}
                />
                <SecretField
                    label={mailbox ? 'New password' : 'Password'}
                    hint={
                        mailbox
                            ? 'Leave it empty to keep the one that’s saved.'
                            : 'Many providers want an app password here, made in your account there. You can’t see it again.'
                    }
                    value={data.password}
                    error={errors.password ?? offline}
                    required={!mailbox}
                    onChange={(password) => setData('password', password)}
                />
                <SwitchField
                    label="My mail server is on my own network"
                    hint="Only turn this on if you run one next to Nanocrew, such as at home. It still needs a valid certificate."
                    error={errors.at_home}
                    checked={data.at_home}
                    onChange={(at_home) => setData('at_home', at_home)}
                />
                <div className="flex flex-wrap gap-2">
                    <Button
                        type="submit"
                        variant={mailbox ? 'outline' : 'default'}
                        disabled={processing}
                    >
                        {processing ? 'Signing in…' : 'Save'}
                    </Button>
                    {mailbox && (
                        <ConfirmButton
                            label="Remove mailbox"
                            title="Remove this mailbox?"
                            action="Remove mailbox"
                            disabled={processing}
                            onConfirm={() =>
                                router.delete(URL, {
                                    ...inBackground,
                                    ...ifOffline(setOffline),
                                    onStart: () => setOffline(undefined),
                                })
                            }
                        >
                            Nobody on this install can write to their nanos by email any more. The
                            mails stay at your provider.
                        </ConfirmButton>
                    )}
                </div>
            </form>
        </section>
    );
}

interface TextProps {
    label: string;
    value: string;
    hint?: string;
    error?: string;
    type?: string;
    inputMode?: 'numeric';
    required?: boolean;
    onChange: (value: string) => void;
}

function TextField({ label, hint, error, required = true, onChange, ...input }: TextProps) {
    return (
        <Field label={label} hint={hint} error={error}>
            {(control) => (
                <Input
                    {...control}
                    {...input}
                    autoComplete="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    maxLength={250}
                    required={required}
                    onChange={(event) => onChange(event.target.value)}
                />
            )}
        </Field>
    );
}
