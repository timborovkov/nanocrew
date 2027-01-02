import { Head } from '@inertiajs/react';

import Intro from '@/components/settings/Intro';
import Channel from '@/components/messaging/Channel';
import EmailMailbox from '@/components/messaging/EmailMailbox';
import LarkSetup from '@/components/messaging/LarkSetup';
import LinkChat from '@/components/messaging/LinkChat';
import LinkedAccount from '@/components/messaging/LinkedAccount';
import LinkedEmail from '@/components/messaging/LinkedEmail';
import LinkEmail from '@/components/messaging/LinkEmail';
import Setup from '@/components/messaging/Setup';
import SlackSetup from '@/components/messaging/SlackSetup';
import SmsSetup from '@/components/messaging/SmsSetup';
import TeamsSetup from '@/components/messaging/TeamsSetup';
import TelegramBot from '@/components/messaging/TelegramBot';
import type {
    Account,
    Bot,
    ChatApp,
    MailAccount,
    Mailbox,
    MailCode,
} from '@/components/messaging/types';
import WaitingMails from '@/components/messaging/WaitingMails';
import WhatsappSetup from '@/components/messaging/WhatsappSetup';
import WritingFirst from '@/components/messaging/WritingFirst';
import { CARRIERS } from '@/lib/carriers';
import { mailWaits } from '@/lib/channels';

interface Props {
    /** The bot this install answers through, once its owner set one up. */
    telegramBot: Bot | null;
    telegramAccount: Account | null;
    slackApp: ChatApp | null;
    slackAccount: Account | null;
    whatsappApp: ChatApp | null;
    whatsappAccount: Account | null;
    teamsApp: ChatApp | null;
    teamsAccount: Account | null;
    larkApp: ChatApp | null;
    larkAccount: Account | null;
    smsApp: ChatApp | null;
    smsAccount: Account | null;
    mailbox: Mailbox | null;
    mailAccount: MailAccount | null;
    mailCode: MailCode | null;
    /** Whether they installed Nanocrew. */
    managesBot: boolean;
    webhookPossible: boolean;
}

export default function Messaging(props: Props) {
    return (
        <>
            <Head title="Messaging" />
            <Intro>Write to your nanos from the apps you use anyway.</Intro>
            <div className="divide-y border-y">
                <Telegram {...props} />
                <Slack {...props} />
                <Whatsapp {...props} />
                <Teams {...props} />
                <Lark {...props} />
                <Sms {...props} />
                <Email {...props} />
            </div>
        </>
    );
}

function Telegram({ telegramBot: bot, telegramAccount, managesBot, webhookPossible }: Props) {
    return (
        <Channel
            name="Telegram"
            about="Write to a nano from Telegram. It’s the same chat as here, and you can answer its questions there too. What you write goes through Telegram’s servers."
            isSetUp={bot !== null}
            isLinked={telegramAccount !== null}
            needsYou={Boolean(bot?.problem ?? telegramAccount?.blocked)}
            managed={managesBot}
        >
            {bot && telegramAccount && (
                <LinkedAccount
                    prop="telegramAccount"
                    where="in Telegram"
                    url="/settings/messaging/account"
                    address={`https://t.me/${bot.username}`}
                    bot={`@${bot.username}`}
                    account={telegramAccount}
                />
            )}
            {bot && !telegramAccount && (
                <LinkChat
                    url="/settings/messaging/code"
                    command="/start"
                    label="Open Telegram"
                    then={`and press Start. Or send this to @${bot.username}:`}
                />
            )}
            {managesBot && (
                <Setup
                    title={bot ? 'Telegram bot' : 'Set up Telegram'}
                    open={bot === null || Boolean(bot.problem)}
                >
                    <TelegramBot
                        key={bot?.username ?? 'new'}
                        bot={bot}
                        webhookPossible={webhookPossible}
                    />
                </Setup>
            )}
        </Channel>
    );
}

function Slack({ slackApp: app, slackAccount, managesBot }: Props) {
    return (
        <Channel
            name="Slack"
            about="Write to a nano in a direct message. It’s the same chat as here. When it needs a yes or no, you get a link back to the app. What you write goes through Slack’s servers, and whoever runs the workspace may be able to read it."
            isSetUp={app !== null}
            isLinked={slackAccount !== null}
            needsYou={Boolean(app?.problem)}
            managed={managesBot}
        >
            {app && slackAccount && (
                <LinkedAccount
                    prop="slackAccount"
                    where="in Slack"
                    url="/settings/messaging/apps/slack/account"
                    address={app.address}
                    bot={`the app in ${app.workspace}`}
                    account={slackAccount}
                />
            )}
            {app && !slackAccount && (
                <LinkChat
                    url="/settings/messaging/apps/slack/code"
                    open={() => app.address}
                    label="Open the app in Slack"
                    then={`(${app.workspace}) and send it this message:`}
                />
            )}
            {managesBot && (
                <Setup
                    title={app ? 'Slack app' : 'Set up Slack'}
                    open={app === null || Boolean(app.problem)}
                >
                    <SlackSetup key={app?.workspace ?? 'none'} app={app} />
                </Setup>
            )}
        </Channel>
    );
}

function Whatsapp({ whatsappApp: app, whatsappAccount, managesBot }: Props) {
    return (
        <Channel
            name="WhatsApp"
            about="Write to a nano from WhatsApp. It’s the same chat as here. When it needs a yes or no, you get a link back to the app. A nano can only write to you there within a day of your last message. What you write goes through Meta’s servers, and Meta can read it."
            isSetUp={app !== null}
            isLinked={whatsappAccount !== null}
            needsYou={needsWork(app)}
            managed={managesBot}
        >
            {app && whatsappAccount && (
                <LinkedAccount
                    prop="whatsappAccount"
                    where="in WhatsApp"
                    url="/settings/messaging/apps/whatsapp/account"
                    address={app.address}
                    bot={app.number ?? app.workspace}
                    account={whatsappAccount}
                />
            )}
            {app && !whatsappAccount && (
                <LinkChat
                    url="/settings/messaging/apps/whatsapp/code"
                    open={(message) => `${app.address}?text=${encodeURIComponent(message)}`}
                    label="Open the chat in WhatsApp"
                    then={`(${app.number ?? app.workspace}) and send it this message:`}
                />
            )}
            {managesBot && (
                <Setup
                    title={app ? 'WhatsApp number' : 'Set up WhatsApp'}
                    open={app === null || needsWork(app)}
                >
                    <WhatsappSetup key={app?.number ?? 'none'} app={app} />
                </Setup>
            )}
        </Channel>
    );
}

function Teams({ teamsApp: app, teamsAccount, managesBot }: Props) {
    return (
        <Channel
            name="Microsoft Teams"
            about="Write to a nano in Teams at work. It’s the same chat as here. When it needs a yes or no, you get a link back to the app. What you write goes through Microsoft’s servers, and your company may be able to read it."
            isSetUp={app !== null}
            isLinked={teamsAccount !== null}
            needsYou={needsWork(app)}
            managed={managesBot}
        >
            {app && teamsAccount && (
                <LinkedAccount
                    prop="teamsAccount"
                    where="in Teams"
                    url="/settings/messaging/apps/teams/account"
                    address={app.address}
                    bot="Nanocrew"
                    account={teamsAccount}
                />
            )}
            {app && !teamsAccount && (
                <LinkChat
                    url="/settings/messaging/apps/teams/code"
                    open={(message) => `${app.address}&message=${encodeURIComponent(message)}`}
                    label="Open the chat in Teams"
                    then="(Nanocrew) and send it this message:"
                />
            )}
            {managesBot && (
                <Setup
                    title={app ? 'Teams app' : 'Set up Teams'}
                    open={app === null || needsWork(app)}
                >
                    <TeamsSetup key={app ? 'set-up' : 'new'} app={app} />
                </Setup>
            )}
        </Channel>
    );
}

function Lark({ larkApp: app, larkAccount, managesBot }: Props) {
    return (
        <Channel
            name="Lark and Feishu"
            about="Write to a nano in Lark, or in Feishu as it’s called in China. It’s the same chat as here. When it needs a yes or no, you get a link back to the app. What you write goes through their servers, and your company may be able to read it."
            isSetUp={app !== null}
            isLinked={larkAccount !== null}
            needsYou={needsWork(app)}
            managed={managesBot}
        >
            {app && larkAccount && (
                <LinkedAccount
                    prop="larkAccount"
                    where="in Lark"
                    url="/settings/messaging/apps/lark/account"
                    address={app.address}
                    bot={app.workspace}
                    account={larkAccount}
                />
            )}
            {app && !larkAccount && (
                <LinkChat
                    url="/settings/messaging/apps/lark/code"
                    open={() => app.address}
                    label="Open the chat in Lark"
                    then={`(${app.workspace}) and send it this message:`}
                />
            )}
            {managesBot && (
                <Setup
                    title={app ? 'Lark app' : 'Set up Lark'}
                    open={app === null || needsWork(app)}
                >
                    <LarkSetup key={app ? 'set-up' : 'new'} app={app} />
                </Setup>
            )}
        </Channel>
    );
}

function Sms({ smsApp: app, smsAccount, managesBot }: Props) {
    return (
        <Channel
            name="SMS"
            about={`Text a nano when you have no internet. You get the start of its answer and a link to the rest. Your carrier and ${app?.carrier ? CARRIERS[app.carrier].name : 'the phone company of the number'} can read what you write. A sender can be faked, so a nano never does anything risky for a text message without a check.`}
            isSetUp={app !== null}
            isLinked={smsAccount !== null}
            needsYou={Boolean(app?.problem)}
            managed={managesBot}
        >
            {app && smsAccount && (
                <LinkedAccount
                    prop="smsAccount"
                    where="by SMS"
                    url="/settings/messaging/apps/sms/account"
                    address={app.address}
                    bot={app.number ?? app.workspace}
                    account={smsAccount}
                />
            )}
            {app && !smsAccount && (
                <LinkChat
                    url="/settings/messaging/apps/sms/code"
                    open={(message) => `${app.address}?&body=${encodeURIComponent(message)}`}
                    label="Write a text message"
                    then={`(${app.number ?? app.workspace}) and send it this message:`}
                />
            )}
            {managesBot && (
                <Setup
                    title={app ? 'SMS number' : 'Set up SMS'}
                    open={app === null || Boolean(app.problem)}
                >
                    <SmsSetup key={app?.number ?? 'none'} app={app} />
                </Setup>
            )}
        </Channel>
    );
}

/** Whether an app that calls this server doesn't work, or never called yet. */
function needsWork(app: ChatApp | null): boolean {
    return app !== null && (app.problem !== null || !app.heard);
}

function Email({ mailbox, mailAccount, mailCode, managesBot }: Props) {
    const isBroken = Boolean(mailbox?.reading_problem ?? mailbox?.sending_problem);

    return (
        <Channel
            name="Email"
            about="Write to a nano by email, and get its answer in the same thread. Answering its questions stays here in the app. What you write goes through your mail providers."
            isSetUp={mailbox !== null}
            isLinked={mailAccount !== null}
            needsYou={isBroken || mailWaits(mailAccount) || Boolean(mailCode?.problem)}
            managed={managesBot}
        >
            {mailbox && mailAccount && <LinkedEmail mailbox={mailbox} account={mailAccount} />}
            {mailAccount && <WaitingMails account={mailAccount} />}
            {mailbox && !mailAccount && <LinkEmail mailbox={mailbox} code={mailCode} />}
            {managesBot && (
                <Setup
                    title={mailbox ? 'Mailbox' : 'Set up email'}
                    open={mailbox === null || isBroken}
                >
                    <EmailMailbox key={mailbox?.address ?? 'none'} mailbox={mailbox} />
                </Setup>
            )}
            {managesBot && mailbox && (
                <Setup title="Writing to others" open={false}>
                    <WritingFirst key={mailbox.address} mailbox={mailbox} />
                </Setup>
            )}
        </Channel>
    );
}
