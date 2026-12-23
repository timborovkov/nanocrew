export interface Bot {
    username: string;
    /** Whether Telegram calls this server, instead of being asked. */
    webhook: boolean;
    /** Why it doesn't work, for whoever set it up. */
    problem: string | null;
}

export interface Account {
    name: string;
    nano_id: number | null;
    notices: boolean;
    /** They blocked the bot in Telegram. */
    blocked: boolean;
}
