import { Head } from '@inertiajs/react';

import LinkTelegram from '@/components/messaging/LinkTelegram';
import LinkedAccount from '@/components/messaging/LinkedAccount';
import TelegramBot from '@/components/messaging/TelegramBot';
import type { Account, Bot } from '@/components/messaging/types';

interface Props {
    /** The bot this install answers through, once its owner set one up. */
    telegramBot: Bot | null;
    telegramAccount: Account | null;
    managesBot: boolean;
    webhookPossible: boolean;
}

export default function Messaging({
    telegramBot,
    telegramAccount,
    managesBot,
    webhookPossible,
}: Props) {
    return (
        <div className="space-y-8">
            <Head title="Messaging" />
            <section aria-labelledby="telegram">
                <h2 id="telegram" className="mb-1 text-heading3 font-medium">
                    Telegram
                </h2>
                <p className="mb-4 text-body text-muted-foreground">
                    Write to a nano from Telegram. It’s the same chat as here, and you can answer
                    its questions there too. What you write goes through Telegram’s servers.
                </p>
                {telegramBot && telegramAccount && (
                    <LinkedAccount bot={telegramBot} account={telegramAccount} />
                )}
                {telegramBot && !telegramAccount && <LinkTelegram bot={telegramBot} />}
                {!telegramBot && !managesBot && (
                    <p className="text-body">
                        Telegram isn’t set up yet. Whoever installed Nanocrew can do that here.
                    </p>
                )}
                {!telegramBot && managesBot && (
                    <p className="text-body">Set up a bot below first.</p>
                )}
            </section>
            {managesBot && (
                <TelegramBot
                    key={telegramBot?.username ?? 'new'}
                    bot={telegramBot}
                    webhookPossible={webhookPossible}
                />
            )}
        </div>
    );
}
