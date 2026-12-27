/** The phone companies that calls and text messages can go through. */
export type Carrier = 'twilio' | 'telnyx' | 'elks';

export interface AboutCarrier {
    name: string;
    /** Where people find what the form asks for. */
    console: string;
    account: { label: string; hint: string } | null;
    token: { label: string; hint: string };
    hasPublicKey: boolean;
    /** What else to do or know before calls work. */
    calls: string;
    /** The same for text messages. */
    texts: string;
    example: string;
}

export const CARRIERS: Record<Carrier, AboutCarrier> = {
    twilio: {
        name: 'Twilio',
        console: 'https://console.twilio.com',
        account: { label: 'Account SID', hint: 'It starts with AC.' },
        token: { label: 'Auth token', hint: 'Right below the SID at Twilio.' },
        hasPublicKey: false,
        calls: 'Under Voice, Geo permissions, allow the countries that nanos may call.',
        texts: 'This server asks for new messages itself, so it needs no public address.',
        example: '+4930123456',
    },
    telnyx: {
        name: 'Telnyx',
        console: 'https://portal.telnyx.com',
        account: null,
        token: { label: 'API key', hint: 'It starts with KEY. Make one under API Keys.' },
        hasPublicKey: true,
        calls: 'Make an outbound voice profile there first, with the countries that nanos may call. Nanocrew adds a voice application of its own.',
        texts: 'Telnyx sends new messages here, so this server needs a public https address. Those that come while it’s off are lost.',
        example: '+4930123456',
    },
    elks: {
        name: '46elks',
        console: 'https://46elks.com/dashboard',
        account: { label: 'API username', hint: 'It starts with u.' },
        token: { label: 'API password', hint: 'Right below the username at 46elks.' },
        hasPublicKey: false,
        calls: 'Nanocrew adds a second number to the account, which only opens the line for the sound.',
        texts: 'This server asks for new messages itself, so it needs no public address.',
        example: '+46701234567',
    },
};

export const CARRIER_OPTIONS = (['twilio', 'telnyx', 'elks'] as const).map((carrier) => ({
    value: carrier,
    label: CARRIERS[carrier].name,
}));

export interface CarrierAccount {
    carrier: Carrier;
    account: string;
    token: string;
    public_key: string;
    number: string;
}

/** Another company knows nothing of this account. The number may well move there. */
export function switchCarrier(carrier: Carrier): Partial<CarrierAccount> {
    return { carrier, account: '', token: '', public_key: '' };
}

/** Whether the token that's saved also fits what's in the form now, so nobody has to enter it again. */
export function keepsToken(
    form: Pick<CarrierAccount, 'carrier' | 'account'>,
    saved: Pick<CarrierAccount, 'carrier' | 'account'> | null,
): boolean {
    if (saved === null || form.carrier !== saved.carrier) {
        return false;
    }

    // Nobody types in the account for Telnyx, which its key tells...
    return CARRIERS[form.carrier].account === null || form.account.trim() === saved.account;
}
