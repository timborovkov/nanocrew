import type { Carrier } from '@/lib/carriers';

export interface Bot {
    username: string;
    /** Whether Telegram calls this server, instead of being asked. */
    webhook: boolean;
    /** Why it doesn't work, for whoever set it up. */
    problem: string | null;
}

/** The app in a Slack workspace or the phone number that nanos answer through. */
export interface ChatApp {
    /** What the workspace or business is called there. */
    workspace: string;
    /** Opens the chat with it. */
    address: string;
    number: string | null;
    /** The phone company, for text messages. */
    carrier: Carrier | null;
    callback: Callback | null;
    /** Whether questions have buttons there, for whoever set it up. */
    buttons: boolean;
    /** Whether anything came from there yet, for whoever set it up. */
    heard: boolean;
    /** Why it doesn't work, for whoever set it up. */
    problem: string | null;
}

/** How an app that calls this server gets here, for whoever set it up. */
export interface Callback {
    address: string;
    /** What it says to prove that it's this server, for an app that wants that. */
    token: string | null;
}

export interface Account {
    name: string;
    nano_id: number | null;
    notices: boolean;
    /** They blocked the bot in Telegram. */
    blocked: boolean;
}

/** The mailbox nanos get mail in. Only whoever installed Nanocrew gets more than its address. */
export interface Mailbox {
    address: string;
    imap_host?: string;
    imap_port?: number;
    smtp_host?: string;
    smtp_port?: number;
    username?: string;
    /** Whether its servers are on this server's own network. */
    at_home?: boolean;
    /** Whether nanos may write to people who never wrote to them, and to how many a day. */
    writes_first?: boolean;
    most_a_day?: number;
    /** Why mail can't be read or sent. */
    reading_problem?: string | null;
    sending_problem?: string | null;
}

export interface MailAccount {
    address: string;
    nano_id: number | null;
    /** Why the last mail that says it's from them wasn't passed on. */
    problem: string | null;
    /** Why mails that are theirs, or may be, weren't passed on, until they've read it. */
    lost: string[];
    /** Where to write to each nano. */
    nanos: { id: number; name: string; address: string }[];
    waiting: WaitingMail[];
}

/** A mail of theirs that no nano gets before they looked at it. */
export interface WaitingMail {
    id: number;
    sent_at: string;
    /** Who gets it. Empty if they can't write to any of them now. */
    nanos: string[];
    /** Exactly what those will read. */
    text: string;
}

/** An address on its way to be linked. */
export interface MailCode {
    /** Where the first code came from. The second one was sent there. */
    address: string | null;
    problem: string | null;
}
