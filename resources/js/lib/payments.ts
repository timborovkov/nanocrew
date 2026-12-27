import { whoMayUse } from '@/lib/keychain';
import { reveal } from '@/lib/reveal';
import type { Pickable } from '@/lib/types';

/** A payment card someone keeps for their nanos. Its number never comes back here. */
export interface SavedCard {
    id: number;
    /** What its owner calls it. */
    name: string;
    brand: string;
    last_four: string;
    expired: boolean;
    all_nanos: boolean;
    nano_ids: number[];
}

/** What a nano wants to pay, on the card its owner answers. */
export interface AskedPayment {
    name: string;
    brand: string;
    last_four: string;
    /** Such as `https://shop.example`. */
    site: string;
    /** The rest is a stranger's: whoever made the page chose it. */
    title: string;
    amounts: string[];
    /** How many lines with an amount came before those. */
    more_amounts: number;
    /** What the button says that it presses. */
    button: string;
    /** Whether the page asks for the security code, which is never saved. */
    wants_code: boolean;
    /** The last payments there, newest first. */
    before: EarlierPayment[];
    /** How they show that it's them, for the first payment at a site. */
    confirm: { has_password: boolean; has_passkey: boolean; provider: string | null } | null;
}

export interface EarlierPayment {
    amount: string;
    purchase: string;
    status: 'began' | 'not_typed' | 'typed' | 'pressed';
    created_at: string;
}

/** Something the nano wrote about a payment, with nothing in it hidden. */
export function said(words: unknown): string {
    return typeof words === 'string' ? reveal(words) : '';
}

/** The part of a number that says which card it is. */
export function endsWith({ brand, last_four }: Pick<SavedCard, 'brand' | 'last_four'>): string {
    return `${brand} •••• ${last_four}`;
}

export function whoMayPay(
    card: Pick<SavedCard, 'all_nanos' | 'nano_ids'>,
    nanos: Pickable[],
): string {
    return whoMayUse({ ...card, asks: true }, nanos);
}

/** That there's more on the page than the card shows, if there is. */
export function leftOut(lines: number): string | null {
    if (lines === 0) {
        return null;
    }

    return lines === 1
        ? 'One more line with an amount is further up on the page.'
        : `${lines} more lines with amounts are further up on the page.`;
}

/** How far an earlier payment got. Only the site knows whether the money is gone. */
export function howItWent({ status }: Pick<EarlierPayment, 'status'>): string {
    switch (status) {
        case 'pressed':
            return 'the button was pressed';
        case 'typed':
            return 'the card was typed, but the button wasn’t pressed';
        case 'not_typed':
            return 'nothing was typed';
        default:
            return 'nobody knows whether it was paid';
    }
}
