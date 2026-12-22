import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import NanoSelect from '@/components/messaging/NanoSelect';
import type { Account, Bot } from '@/components/messaging/types';
import SwitchField from '@/components/SwitchField';
import { ifOffline, inBackground, inTurn } from '@/lib/saves';
import type { SharedProps } from '@/lib/types';

const URL = '/settings/messaging/account';

export default function LinkedAccount({ bot, account }: { bot: Bot; account: Account }) {
    const { crew } = usePage<SharedProps>().props;
    const [error, setError] = useState<string>();

    function save(choice: { nano_id: number } | { notices: boolean }) {
        setError(undefined);
        inTurn((done) =>
            router.patch(URL, choice, {
                ...inBackground,
                ...ifOffline(setError),
                onError: (errors) => setError(errors.nano_id),
                onFinish: done,
            }),
        );
    }

    return (
        <div className="space-y-5 rounded-xl border p-4">
            <p className="text-body wrap-anywhere">
                Linked to <span className="font-medium">{account.name}</span>. Write to{' '}
                <a
                    href={`https://t.me/${bot.username}`}
                    target="_blank"
                    rel="noreferrer"
                    className="underline underline-offset-4"
                >
                    @{bot.username}
                </a>
                .
            </p>
            {account.blocked && (
                <p role="status" className="text-body-sm text-warning">
                    You blocked the bot in Telegram, so nothing arrives there. Unblock it and send
                    it a message.
                </p>
            )}
            <NanoSelect
                crew={crew}
                nanoId={account.nano_id}
                error={error}
                onPick={(nano_id) => save({ nano_id })}
            />
            <SwitchField
                label="Notify me in Telegram"
                hint="About work you started here in the app, from any nano. Replies to what you write in Telegram always arrive."
                checked={account.notices}
                onChange={(notices) => save({ notices })}
            />
            <ConfirmButton
                label="Unlink"
                title="Unlink this Telegram account?"
                action="Unlink"
                size="sm"
                onConfirm={() => router.delete(URL, { ...inBackground, ...ifOffline(setError) })}
            >
                Your nanos stop answering it. The chat stays here and in Telegram.
            </ConfirmButton>
        </div>
    );
}
