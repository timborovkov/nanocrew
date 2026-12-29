import { useEffect, useEffectEvent } from 'react';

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
    if (!navigationOf(window)) {
        numberEntries();
    }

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

    useEffect(() => (hasTyped ? keepHere((go) => ask(go)) : undefined), [hasTyped]);
}

/** Ask before the page goes away, until the function this returns is called. */
export function keepHere(ask: Typing['ask']): () => void {
    const mine: Typing = { here: entryIndex(), isReturning: false, ask };
    // One of its own, or whoever else asks would take it away...
    const askFirst = (event: BeforeUnloadEvent) => event.preventDefault();

    typing = mine;
    window.addEventListener('beforeunload', askFirst);

    return () => {
        window.removeEventListener('beforeunload', askFirst);

        if (typing === mine) {
            typing = undefined;
        }
    };
}

/** A browser that can't tell gets one step forward, because nearly everyone goes back. */
export function stepsBetween(there: number | undefined, here: number | undefined): number {
    return there === undefined || here === undefined ? 1 : here - there || 1;
}

export function entryIndex(): number | undefined {
    const navigation = navigationOf(window);

    return navigation ? navigation.currentEntry?.index : numberOf(window.history);
}

function navigationOf(browser: { navigation?: { currentEntry: { index: number } | null } }) {
    return browser.navigation;
}

/** Not every browser says where it is in what it went through, so each entry gets a number. */
function numberEntries(): void {
    const { history } = window;
    const push = history.pushState.bind(history);
    const replace = history.replaceState.bind(history);

    history.pushState = (state, ...rest) =>
        push({ ...state, number: (numberOf(history) ?? 0) + 1 }, ...rest);
    history.replaceState = (state, ...rest) =>
        replace(state && { ...state, number: numberOf(history) ?? 0 }, ...rest);
}

function numberOf(history: History): number | undefined {
    return (history.state as { number?: number } | null)?.number;
}
