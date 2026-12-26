import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import NanoSelect from '@/components/messaging/NanoSelect';
import type { Account } from '@/components/messaging/types';
import SwitchField from '@/components/SwitchField';
import { ifOffline, inBackground, inTurn, orSay } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

interface Props {
    /** The page's prop that has the account. */
    prop: string;
    /** Where the account is, such as “in Slack”. */
    where: string;
    /** Where their choices are saved. */
    url: string;
    /** Where to write to the bot, and what it's called. */
    address: string;
    bot: string;
    account: Account;
}

export default function LinkedAccount({ prop, where, url, address, bot, account }: Props) {
    const { crew } = usePage<SharedProps>().props;
    const [error, setError] = useState<string>();

    function save(choice: { nano_id: number } | { notices: boolean }) {
        setError(undefined);
        inTurn((done) =>
            router.patch(url, choice, {
                ...inBackground,
                ...orSay(setError),
                optimistic: () => ({ [prop]: { ...account, ...choice } }),
                onError: (errors) => setError(errors.nano_id),
                onFinish: done,
            }),
        );
    }

    return (
        <div className="space-y-5">
            <p className="text-body wrap-anywhere">
                Linked to <span className="font-medium">{account.name}</span>. Write to{' '}
                <a
                    href={address}
                    target={address.startsWith('https:') ? '_blank' : undefined}
                    rel="noreferrer"
                    className="text-link hover:underline"
                >
                    {bot}
                </a>
                .
            </p>
            {account.blocked && (
                <p role="status" className="text-body-sm text-warning">
                    You blocked the bot, so nothing arrives there. Unblock it and send it a message.
                </p>
            )}
            <NanoSelect
                crew={crew}
                nanoId={account.nano_id}
                error={error}
                onPick={(nano_id) => save({ nano_id })}
            />
            <SwitchField
                label={`Notify me ${where}`}
                hint={`About work you started here in the app, from any nano. Replies to what you write ${where} always arrive.`}
                checked={account.notices}
                onChange={(notices) => save({ notices })}
            />
            <ConfirmButton
                label="Unlink"
                title="Unlink this account?"
                action="Unlink"
                size="sm"
                onConfirm={() => router.delete(url, { ...inBackground, ...ifOffline(setError) })}
            >
                Your nanos stop answering it. The chat stays here and there.
            </ConfirmButton>
        </div>
    );
}
