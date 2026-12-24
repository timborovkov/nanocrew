import { useEffect, useEffectEvent } from 'react';

import { stay } from '@/lib/new-tasks';

interface Typing {
    /** Where the page is in what the browser went through, if it can tell. */
    here: number | undefined;
    /** Whether the browser is on its way back to it. */
    isReturning: boolean;
    ask: (go: () => void) => void;
}

let typing: Typing | undefined;

/**
 * Lets `useStay` stop the Back button. Called once, before Inertia listens too: browsers call whoever
 * came first, and Inertia would show the other page.
 */
export function guardTyping(): void {
    window.addEventListener('popstate', (event) => {
        if (!typing) {
            return;
        }

        event.stopImmediatePropagation();

        if (typing.isReturning) {
            typing.isReturning = false;

            return;
        }

        const steps = stepsBetween(entryIndex(), typing.here);

        typing.isReturning = true;
        window.history.go(steps);
        typing.ask(() => {
            typing = undefined;
            window.history.go(-steps);
        });
    });
}

/**
 * As long as someone typed something, the browser's Back button asks first, and so does closing the
 * tab. `onLeave` gets a function that goes there after all.
 */
export function useStay(hasTyped: boolean, onLeave: (go: () => void) => void): void {
    const ask = useEffectEvent(onLeave);

    useEffect(() => {
        if (!hasTyped) {
            return undefined;
        }

        const mine: Typing = { here: entryIndex(), isReturning: false, ask: (go) => ask(go) };

        typing = mine;
        window.addEventListener('beforeunload', stay);

        return () => {
            window.removeEventListener('beforeunload', stay);

            if (typing === mine) {
                typing = undefined;
            }
        };
    }, [hasTyped]);
}

/** A browser that can't tell gets one step forward, because nearly everyone goes back. */
export function stepsBetween(there: number | undefined, here: number | undefined): number {
    return there === undefined || here === undefined ? 1 : here - there || 1;
}

function entryIndex(): number | undefined {
    const { navigation } = window as { navigation?: { currentEntry?: { index: number } | null } };

    return navigation?.currentEntry?.index;
}
