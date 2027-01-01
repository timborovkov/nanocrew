import { flushSync } from 'react-dom';

/** As the `ref` of what took the place of the button someone just pressed, so that's where they go on. */
export function takeFocus(element: HTMLElement | null): void {
    element?.focus();
}

/** Change what the page shows, and go on at `next` if what had the focus is gone with it. */
export function replace(change: () => void, next: () => HTMLElement | null | undefined): void {
    flushSync(change);

    if (document.activeElement === document.body) {
        next()?.focus();
    }
}
