const MOVES = new Set(['Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End']);

/**
 * Notes on the page whether someone points or moves with the keyboard, for `focus-visible` in `app.css`.
 *
 * Browsers also show a ring for what a click opened, if someone typed just before. Until someone points,
 * it's up to the browser, so a ring is never missing for whoever only has a keyboard.
 */
export function watchPointing(page: Document = document) {
    const { dataset } = page.documentElement;

    page.addEventListener(
        'pointerdown',
        () => {
            dataset.points = '';
        },
        { capture: true, passive: true },
    );
    page.addEventListener(
        'keydown',
        ({ key, target }) => {
            // Moving through a text isn't moving through the page...
            if (key === 'Tab' || (MOVES.has(key) && !isWriting(target))) {
                delete dataset.points;
            }
        },
        { capture: true, passive: true },
    );
}

function isWriting(target: EventTarget | null) {
    return target instanceof Element && target.matches('input, textarea, [contenteditable]');
}
