import { useSyncExternalStore } from 'react';

/** What someone selected inside of one element with `data-selectable`. */
export interface Selected {
    /** What that attribute says, such as a message's key. */
    name: string;
    text: string;
    /** Where a button for it goes, inside of that element. */
    place: Place;
}

interface Place {
    top: number;
    left: number;
    /** Whether it's under the words, because there's no room above them. */
    isBelow: boolean;
}

/** How much room the button takes, with some space between it and the words. */
const WIDTH = 80;
const HEIGHT = 36;

const listeners = new Set<() => void>();

let selected: Selected | undefined;

/** Whether a mouse or finger is down, so they may not be done selecting. */
let isPressed = false;

/** What's selected in the element with this name, once they're done selecting. */
export function useSelected(name: string): Selected | undefined {
    const read = () => (selected?.name === name ? selected : undefined);

    return useSyncExternalStore(subscribe, read, () => undefined);
}

function subscribe(listener: () => void): () => void {
    if (listeners.size === 0) {
        document.addEventListener('selectionchange', look);
        document.addEventListener('pointerdown', onDown, true);
        document.addEventListener('pointerup', onUp, true);
        document.addEventListener('pointercancel', onUp, true);
    }

    listeners.add(listener);

    return () => {
        listeners.delete(listener);

        if (listeners.size === 0) {
            document.removeEventListener('selectionchange', look);
            document.removeEventListener('pointerdown', onDown, true);
            document.removeEventListener('pointerup', onUp, true);
            document.removeEventListener('pointercancel', onUp, true);
            selected = undefined;
            isPressed = false;
        }
    };
}

function onDown(): void {
    isPressed = true;
}

function onUp(): void {
    isPressed = false;
    look();
}

function look(): void {
    const next = isPressed ? undefined : read();

    if (next || selected) {
        selected = next;
        listeners.forEach((listener) => listener());
    }
}

function read(): Selected | undefined {
    const selection = getSelection();

    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
        return undefined;
    }

    const range = selection.getRangeAt(0).cloneRange();
    const { startContainer: from } = range;
    const home = (from instanceof Element ? from : from.parentElement)?.closest<HTMLElement>(
        '[data-selectable]',
    );
    const text = selection.toString().trim();

    if (!home || !text) {
        return undefined;
    }

    // Three clicks on the last lines also select the very start of what comes after them...
    if (!home.contains(range.endContainer)) {
        const beyond = range.cloneRange();
        beyond.setStartAfter(home);

        if (beyond.toString().trim()) {
            return undefined;
        }

        range.setEnd(home, home.childNodes.length);
    }

    const { top, bottom, width, left } = range.getBoundingClientRect();
    // Where the first line begins, because the others may go further left...
    const start = range.getClientRects()[0]?.left ?? left;

    return {
        name: home.dataset.selectable ?? '',
        text,
        place: placeFor(
            { top, bottom, width, left: start },
            home.getBoundingClientRect(),
            home.closest('[data-scroller]')?.getBoundingClientRect().top ?? 0,
        ),
    };
}

type Box = Pick<DOMRect, 'top' | 'bottom' | 'left' | 'width'>;

/** Above where the words begin, or under them if that's out of sight. `edge` is where the chat's view starts. */
export function placeFor(words: Box, home: Box, edge: number): Place {
    const isBelow = words.top - HEIGHT < edge;

    return {
        top: (isBelow ? words.bottom : words.top) - home.top,
        // A short message is narrower than the button, and may be at the right side of the screen...
        left: Math.min(words.left - home.left, home.width - WIDTH),
        isBelow,
    };
}
