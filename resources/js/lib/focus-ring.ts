const MOVES = new Set(['Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End']);

/**
 * Notes on what has the focus that a click brought it there, for `focus-visible` in `app.css`.
 *
 * Browsers also show a ring for what a click opened, if someone typed just before. Until someone points,
 * it's up to the browser, so a ring is never missing for whoever only has a keyboard. It isn't noted on
 * the page as a whole, because a browser would then style all of it again with each change.
 */
export function watchPointing(page: Document = document, view: EventTarget = window) {
    let isPointing = false;

    const note = (element: EventTarget | null) => {
        // Drawings and other parts of a page can have the focus as well...
        const dataset = (element as Partial<HTMLElement> | null)?.dataset;

        if (dataset && isPointing) {
            dataset.pointed = '';
        } else {
            delete dataset?.pointed;
        }
    };
    const change = (points: boolean) => {
        if (isPointing !== points) {
            isPointing = points;
            note(page.activeElement);
        }
    };
    const options = { capture: true, passive: true };

    page.addEventListener('focusin', ({ target }) => note(target), options);
    page.addEventListener(
        'pointerdown',
        ({ pointerType }) => {
            // What imitates a click, such as a screen reader or voice control, says no kind...
            if (pointerType) {
                change(true);
            }
        },
        options,
    );
    page.addEventListener(
        'keydown',
        ({ key, target }) => {
            // Moving through a text isn't moving through the page...
            if (key === 'Tab' || (MOVES.has(key) && !isWriting(target))) {
                change(false);
            }
        },
        options,
    );
    // Nobody can tell how someone comes back from a frame or another window...
    view.addEventListener('blur', () => change(false));
}

const PICKED = 'input:is([type=radio], [type=checkbox], [type=range], [type=color])';

function isWriting(target: EventTarget | null) {
    return (
        target instanceof Element &&
        target.matches('input, textarea, [contenteditable]') &&
        !target.matches(PICKED)
    );
}
