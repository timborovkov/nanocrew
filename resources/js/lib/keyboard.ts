import { useEffect } from 'react';

/** Less than this is a bar of the browser that comes and goes, not a keyboard. */
const LEAST = 100;

/** How much of a page a keyboard covers. Someone who zoomed in also sees less, but nothing covers that. */
export function covered(page: number, seen: { height: number; scale: number }): number {
    const hidden = Math.round(page - seen.height);

    return hidden > LEAST && Math.abs(seen.scale - 1) < 0.01 ? hidden : 0;
}

/**
 * Keep the page above the keyboard. Most browsers make the page smaller by themselves, because
 * `app.html` asks for it. An iPhone lays its keyboard over the page and moves that up, so the bar on
 * top would be gone.
 */
export function useKeyboard(): void {
    useEffect(() => {
        const seen = window.visualViewport;
        const root = document.documentElement;

        const follow = () => {
            const hidden = seen ? covered(root.clientHeight, seen) : 0;

            root.style.setProperty('--keyboard', `${hidden}px`);

            if (hidden > 0) {
                // The keyboard covers the bar at the bottom of the screen too...
                root.style.setProperty('--safe-bottom', '0px');
                document.activeElement?.scrollIntoView({ block: 'nearest' });
                window.scrollTo(0, 0);
            } else {
                root.style.removeProperty('--safe-bottom');
            }
        };

        seen?.addEventListener('resize', follow);

        return () => {
            seen?.removeEventListener('resize', follow);
            root.style.removeProperty('--keyboard');
            root.style.removeProperty('--safe-bottom');
        };
    }, []);
}
