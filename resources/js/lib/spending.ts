import type { SharedProps } from '@/lib/types';
import { money } from '@/lib/usage';

export const MOST = 1_000_000;

export const UNCLEAR = 'Type an amount in dollars, such as 20.';

/** The amount someone typed, null for no limit, or undefined if it isn't an amount. */
export function readLimit(text: string): number | null | undefined {
    const typed = text.replaceAll(/[\s$]/g, '');

    if (typed === '') {
        return null;
    }

    // A comma with one or two digits after it is how many people write cents...
    const plain = typed.replace(/,(\d{1,2})$/, '.$1').replaceAll(/,(?=\d{3})/g, '');

    if (!/^\d+(\.\d{1,2})?$/.test(plain)) {
        return undefined;
    }

    const amount = Number(plain);

    return amount > 0 && amount <= MOST ? amount : undefined;
}

/** How much of a limit is used, in words and in percent. */
export function progress(spent: number, limit: number): { text: string; percent: number } {
    return {
        text: `${money(spent)} of ${money(limit)} this month`,
        percent: Math.min(100, (spent / limit) * 100),
    };
}

/** What's left of a limit, in words, and how much of it is used, in percent. */
export function left(spent: number, limit: number): { text: string; percent: number } {
    return {
        text: `${money(Math.max(0, limit - spent))} left of ${money(limit)}`,
        percent: progress(spent, limit).percent,
    };
}

/** What to say above every page while nanos are held back. */
export function onHold(hold: SharedProps['onHold']): string | undefined {
    switch (hold) {
        case 'paused':
            return 'All your nanos are paused.';
        case 'spent':
            return 'You reached your spending limit for this month.';
        default:
            return undefined;
    }
}
