const FOUND_FOR = 1600;

export function messageId(key: string): string {
    return `message-${key}`;
}

export function cardId(messageKey: number): string {
    return `card-${messageKey}`;
}

/** Bring something in the chat into view and point it out. Returns false if it isn't on the page. */
export function jumpTo(id: string): boolean {
    const element = document.getElementById(id);

    if (!element) {
        return false;
    }

    const isCalm = matchMedia('(prefers-reduced-motion: reduce)').matches;

    // Focus tells a screen reader, and lets someone go on by keyboard from there...
    element.focus({ preventScroll: true });
    element.scrollIntoView({ block: 'center', behavior: isCalm ? 'auto' : 'smooth' });
    element.dataset.found = '';
    setTimeout(() => delete element.dataset.found, FOUND_FOR);

    return true;
}
