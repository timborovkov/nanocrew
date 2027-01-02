const FOUND_FOR = 1600;

/** Tells the timeline to stop following what's new, because someone goes to something older. */
export const LEAVE = 'leave-latest';

/** Tells the timeline right before and after older lines are drawn, so it doesn't take them for new ones. */
export const GROWS_ABOVE = 'grows-above';

export function messageId(key: string): string {
    return `message-${key}`;
}

export function cardId(messageKey: number): string {
    return `card-${messageKey}`;
}

/** Bring something in the chat into view and point it out. Returns false if it isn't on the page. */
export function jumpTo(id: string, smoothly = true): boolean {
    const element = document.getElementById(id);
    const scroller = element?.closest('[data-scroller]');

    if (!element || !scroller) {
        return false;
    }

    // A mail is folded until someone wants to read it...
    if (element instanceof HTMLDetailsElement) {
        element.open = true;
    }

    // Words that were never on screen only have a guessed height (`chat.css`), and it would land elsewhere...
    scroller.setAttribute('data-jumping', '');

    // Focus tells a screen reader, and lets someone go on by keyboard from there...
    element.focus({ preventScroll: true });
    center(element, scroller, smoothly && !matchMedia('(prefers-reduced-motion: reduce)').matches);
    element.dataset.found = '';
    setTimeout(() => {
        delete element.dataset.found;
        scroller.removeAttribute('data-jumping');
    }, FOUND_FOR);

    return true;
}

/** Whether something is on the page yet. */
export function isDrawn(id: string): boolean {
    return document.getElementById(id) !== null;
}

/** Unlike `scrollIntoView`, this never moves the page around the chat. */
function center(element: HTMLElement, scroller: Element, smoothly: boolean): void {
    const [target, view] = [element.getBoundingClientRect(), scroller.getBoundingClientRect()];
    // The start of something taller than the chat matters more than its middle...
    const room = Math.max(16, (view.height - target.height) / 2);
    const by = target.top - view.top - room;

    if (by < -1) {
        scroller.dispatchEvent(new Event(LEAVE));
    }

    scroller.scrollBy({ top: by, behavior: smoothly ? 'smooth' : 'auto' });
}
