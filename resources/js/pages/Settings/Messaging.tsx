import { Head } from '@inertiajs/react';

import EmailMailbox from '@/components/messaging/EmailMailbox';
import LinkEmail from '@/components/messaging/LinkEmail';
import LinkedEmail from '@/components/messaging/LinkedEmail';
import LinkSlack from '@/components/messaging/LinkSlack';
import LinkTelegram from '@/components/messaging/LinkTelegram';
import LinkedAccount from '@/components/messaging/LinkedAccount';
import SlackSetup from '@/components/messaging/SlackSetup';
import TelegramBot from '@/components/messaging/TelegramBot';
import WaitingMails from '@/components/messaging/WaitingMails';
import type {
    Account,
    Bot,
    MailAccount,
    Mailbox,
    MailCode,
    SlackApp,
} from '@/components/messaging/types';

interface Props {
    /** The bot this install answers through, once its owner set one up. */
    telegramBot: Bot | null;
    telegramAccount: Account | null;
    slackApp: SlackApp | null;
    slackAccount: Account | null;
    mailbox: Mailbox | null;
    mailAccount: MailAccount | null;
    mailCode: MailCode | null;
    /** Whether they installed Nanocrew. */
    managesBot: boolean;
    webhookPossible: boolean;
}

export default function Messaging({
    telegramBot,
    telegramAccount,
    slackApp,
    slackAccount,
    mailbox,
    mailAccount,
    mailCode,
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
                    <LinkedAccount
                        where="Telegram"
                        url="/settings/messaging/account"
                        address={`https://t.me/${telegramBot.username}`}
                        bot={`@${telegramBot.username}`}
                        account={telegramAccount}
                    />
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
            <Slack app={slackApp} account={slackAccount} managesApp={managesBot} />
            {managesBot && <SlackSetup key={slackApp?.workspace ?? 'none'} app={slackApp} />}
            <Email
                mailbox={mailbox}
                account={mailAccount}
                code={mailCode}
                managesMailbox={managesBot}
            />
            {managesBot && <EmailMailbox key={mailbox?.address ?? 'none'} mailbox={mailbox} />}
        </div>
    );
}

interface SlackProps {
    app: SlackApp | null;
    account: Account | null;
    managesApp: boolean;
}

function Slack({ app, account, managesApp }: SlackProps) {
    return (
        <section aria-labelledby="slack">
            <h2 id="slack" className="mb-1 text-heading3 font-medium">
                Slack
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Write to a nano in a direct message. It’s the same chat as here. When it needs a yes
                or no, you get a link back to the app. What you write goes through Slack’s servers,
                and whoever runs the workspace may be able to read it.
            </p>
            {app && account && (
                <LinkedAccount
                    where="Slack"
                    url="/settings/messaging/slack/account"
                    address={app.address}
                    bot={`the app in ${app.workspace}`}
                    account={account}
                />
            )}
            {app && !account && <LinkSlack app={app} />}
            {!app && (
                <p className="text-body">
                    {managesApp
                        ? 'Set up the app below first.'
                        : 'Slack isn’t set up yet. Whoever installed Nanocrew can do that here.'}
                </p>
            )}
        </section>
    );
}

interface EmailProps {
    mailbox: Mailbox | null;
    account: MailAccount | null;
    code: MailCode | null;
    managesMailbox: boolean;
}

function Email({ mailbox, account, code, managesMailbox }: EmailProps) {
    return (
        <section aria-labelledby="email">
            <h2 id="email" className="mb-1 text-heading3 font-medium">
                Email
            </h2>
            <p className="mb-4 text-body text-muted-foreground">
                Write to a nano by email, and get its answer in the same thread. Answering its
                questions stays here in the app. What you write goes through your mail providers.
            </p>
            {mailbox && account && <LinkedEmail mailbox={mailbox} account={account} />}
            {account && <WaitingMails account={account} />}
            {mailbox && !account && <LinkEmail mailbox={mailbox} code={code} />}
            {!mailbox && !managesMailbox && (
                <p className="text-body">
                    Email isn’t set up yet. Whoever installed Nanocrew can do that here.
                </p>
            )}
            {!mailbox && managesMailbox && (
                <p className="text-body">Set up a mailbox below first.</p>
            )}
        </section>
    );
}
