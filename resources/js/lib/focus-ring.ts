const MOVES = new Set(['Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End']);

/**
 * Notes on the page whether someone points or moves with the keyboard, for `focus-visible` in `app.css`.
 *
 * Browsers also show a ring for what a click opened, if someone typed just before. Until someone points,
 * it's up to the browser, so a ring is never missing for whoever only has a keyboard.
 */
export function watchPointing(page: Document = document, view: EventTarget = window) {
    const { dataset } = page.documentElement;

    page.addEventListener(
        'pointerdown',
        ({ pointerType }) => {
            // What imitates a click, such as a screen reader or voice control, says no kind...
            if (pointerType) {
                dataset.points = '';
            }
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
    // Nobody can tell how someone comes back from a frame or another window...
    view.addEventListener('blur', () => {
        delete dataset.points;
    });
}

const PICKED = 'input:is([type=radio], [type=checkbox], [type=range], [type=color])';

function isWriting(target: EventTarget | null) {
    return (
        target instanceof Element &&
        target.matches('input, textarea, [contenteditable]') &&
        !target.matches(PICKED)
    );
}
