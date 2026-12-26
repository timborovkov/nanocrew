import { useEffect } from 'react';

import { holdStill } from '@/lib/still';

/** Less than this is a bar of the browser that comes and goes, not a keyboard. */
const LEAST = 100;

/** How long the keyboard may take to leave after a field lets go of it. */
const SETTLE = 350;

/** How long after the last slide the page is looked at again, once a finger or an animation is done. */
const REST = 120;

/** How much of a page a keyboard covers. Someone who zoomed in also sees less, but nothing covers that. */
export function covered(page: number, seen: { height: number; scale: number }): number {
    const hidden = Math.round(page - seen.height);

    return hidden > LEAST && Math.abs(seen.scale - 1) < 0.01 ? hidden : 0;
}

/**
 * Whether the page is still as small as it was under the keyboard, with no keyboard over it. An
 * iPhone in a window of its own does this sometimes, and stays that way until the screen is measured
 * again. `full` is the tallest the page has been.
 */
export function shrunk(full: number, page: number, scale: number): boolean {
    return full - page > LEAST && Math.abs(scale - 1) < 0.01;
}

/** The part of the visual viewport we look at. A test gives less than a real one has. */
export interface Seen {
    height: number;
    scale: number;
    offsetTop?: number;
    addEventListener(type: string, listener: () => void): void;
    removeEventListener(type: string, listener: () => void): void;
}

/**
 * Keep the page above the keyboard. Most browsers make the page smaller by themselves, because
 * `app.html` asks for it. An iPhone lays its keyboard over the page and moves that up, so the bar on
 * top would be gone. It also moves the page to show the field someone tapped, which is a scroll and
 * not a resize, and may come after it. The page is already as tall as what's in view, so any slide
 * would push it out of sight, and it's always taken back.
 *
 * Once the keyboard leaves, an iPhone in a window of its own sometimes keeps the page small. Hiding
 * the screen for a moment and showing it again makes it measure the page once more.
 */
export function watchKeyboard(
    seen: Seen | null,
    root: HTMLElement,
    view: Window,
    page: Document,
): () => void {
    /** The tallest the page was without a keyboard, and the width it was then. */
    let full = root.clientHeight;
    let wide = view.innerWidth;
    /** A keyboard has been over the page since it was last this tall. Only then can it stay small. */
    let raised = false;
    let last = -1;
    let leaving: ReturnType<typeof setTimeout> | undefined;
    let resting: ReturnType<typeof setTimeout> | undefined;
    let letGo: (() => void) | undefined;

    /** Whether the page is at the size it has without a keyboard. Someone who zoomed in sees less on purpose. */
    const whole = () => Math.abs((seen?.scale ?? 1) - 1) < 0.01;

    /** Look at the page once more a moment after the keyboard should have gone. */
    const settle = () => {
        clearTimeout(leaving);
        leaving = setTimeout(() => {
            follow();
            measureAgain();
        }, SETTLE);
    };

    const follow = () => {
        const hidden = seen ? covered(root.clientHeight, seen) : 0;
        const opened = hidden > 0 && hidden !== last;
        const closed = hidden === 0 && last > 0;

        root.style.setProperty('--keyboard', `${hidden}px`);
        last = hidden;

        if (hidden > 0) {
            // The keyboard covers the bar at the bottom of the screen too...
            root.style.setProperty('--safe-bottom', '0px');
            raised = true;
            letGo ??= holdStill(page);

            if (opened) {
                page.activeElement?.scrollIntoView({ block: 'nearest' });
            }

            view.scrollTo(0, 0);
            rest();

            return;
        }

        root.style.removeProperty('--safe-bottom');
        letGo?.();
        letGo = undefined;

        if (view.innerWidth !== wide) {
            // Turned sideways, so the page is small for a reason of its own...
            wide = view.innerWidth;
            full = root.clientHeight;
            raised = false;
        } else if (!shrunk(full, root.clientHeight, seen?.scale ?? 1)) {
            full = Math.max(full, root.clientHeight);
            raised = false;
        }

        if (closed) {
            // The keyboard may have gone without the field saying so, as with the keyboard's own Done...
            settle();
        }
    };

    /** Whoever zoomed in moves around the page on purpose. Otherwise nothing but its parts scrolls. */
    const putBack = () => {
        if (whole() && ((seen?.offsetTop ?? 0) !== 0 || view.scrollY !== 0)) {
            view.scrollTo(0, 0);
        }
    };

    /** An iPhone may ignore us while a finger or its own animation still moves the page, so look again. */
    const rest = () => {
        clearTimeout(resting);
        resting = setTimeout(putBack, REST);
    };

    /** A browser moving the page for a field is a scroll, not a resize, and some don't resize at all. */
    const slide = () => {
        const hidden = seen ? covered(root.clientHeight, seen) : 0;

        if (hidden !== last) {
            follow();
        }

        putBack();
        rest();
    };

    /** Ask the browser to measure the screen again, when it kept the size it had under a keyboard. */
    const measureAgain = () => {
        if (
            !raised ||
            !whole() ||
            !shrunk(full, root.clientHeight, seen?.scale ?? 1) ||
            isTyping(page.activeElement)
        ) {
            return;
        }

        const screen = page.querySelector<HTMLElement>('.app-screen');

        if (!screen) {
            return;
        }

        // Where each part of the page was. Hiding the screen loses the place of anything that
        // scrolls, marked as a scroller or not, and it has to be put back.
        const places = [...page.querySelectorAll<HTMLElement>('*')]
            .filter((part) => part.scrollTop > 0)
            .map((part) => [part, part.scrollTop] as const);

        screen.style.display = 'none';
        void screen.offsetHeight;
        screen.style.display = '';

        for (const [part, top] of places) {
            part.scrollTop = top;
        }

        // Showing the screen anew makes the browser measure the page again. It may have done so
        // already, or say so with a resize in a moment.
        follow();
    };

    seen?.addEventListener('resize', follow);
    seen?.addEventListener('scroll', slide);
    view.addEventListener('scroll', slide);
    page.addEventListener('focusout', settle);
    view.addEventListener('pageshow', follow);
    view.addEventListener('orientationchange', follow);

    follow();

    return () => {
        clearTimeout(leaving);
        clearTimeout(resting);
        letGo?.();
        seen?.removeEventListener('resize', follow);
        seen?.removeEventListener('scroll', slide);
        view.removeEventListener('scroll', slide);
        page.removeEventListener('focusout', settle);
        view.removeEventListener('pageshow', follow);
        view.removeEventListener('orientationchange', follow);
        root.style.removeProperty('--keyboard');
        root.style.removeProperty('--safe-bottom');
    };
}

/** Whether something on the page may still be holding the keyboard. */
function isTyping(element: { tagName?: string; isContentEditable?: boolean } | null): boolean {
    return (
        !!element &&
        (element.isContentEditable === true ||
            ['INPUT', 'TEXTAREA', 'SELECT'].includes(element.tagName ?? ''))
    );
}

export function useKeyboard(): void {
    useEffect(() => {
        const seen = window.visualViewport as unknown as Seen | null;

        return watchKeyboard(seen, document.documentElement, window, document);
    }, []);
}
