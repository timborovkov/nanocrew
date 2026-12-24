import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import CopyLine from '@/components/CopyLine';
import NanoSelect from '@/components/messaging/NanoSelect';
import type { MailAccount, Mailbox } from '@/components/messaging/types';
import { ifOffline, inBackground, inTurn } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

const URL = '/settings/messaging/address';

interface Props {
    mailbox: Mailbox;
    account: MailAccount;
}

export default function LinkedEmail({ mailbox, account }: Props) {
    const { crew } = usePage<SharedProps>().props;
    const [error, setError] = useState<string>();

    function save(nano_id: number) {
        setError(undefined);
        inTurn((done) =>
            router.patch(
                URL,
                { nano_id },
                {
                    ...inBackground,
                    ...ifOffline(setError),
                    onError: (errors) => setError(errors.nano_id),
                    onFinish: done,
                },
            ),
        );
    }

    return (
        <div className="space-y-5 rounded-xl border p-4">
            <p className="text-body wrap-anywhere">
                Linked to <span className="font-medium">{account.address}</span>. Write from there
                to:
            </p>
            <CopyLine label="Address" text={mailbox.address} />
            {account.problem && (
                <p role="status" className="text-body-sm wrap-anywhere text-warning">
                    {account.problem}
                </p>
            )}
            <NanoSelect crew={crew} nanoId={account.nano_id} error={error} onPick={save} />
            {account.nanos.length > 1 && (
                <details className="text-body">
                    <summary className="cursor-pointer font-medium">
                        An address for each nano
                    </summary>
                    <p className="mt-2 mb-3 text-body-sm text-muted-foreground">
                        These work if your mail provider supports addresses with a plus. Send
                        yourself one first.
                    </p>
                    <div className="space-y-3">
                        {account.nanos.map(({ id, name, address }) => (
                            <CopyLine key={id} label={name} text={address} />
                        ))}
                    </div>
                </details>
            )}
            <ConfirmButton
                label="Unlink"
                title="Unlink this address?"
                action="Unlink"
                size="sm"
                onConfirm={() => router.delete(URL, { ...inBackground, ...ifOffline(setError) })}
            >
                Your nanos stop answering it at once. The chat stays here, and mails stay in your
                mailbox.
            </ConfirmButton>
        </div>
    );
}
