import { useLayoutEffect } from 'react';

/**
 * Notes on the page itself that the app fills the screen, so `app.css` keeps the screen from scrolling.
 *
 * With `html:has(.app-screen)`, browsers look at all of the page again with everything that changes in it.
 * In a long chat, that made each key someone types slow.
 */
export function useAppScreen(): void {
    useLayoutEffect(() => {
        const { dataset } = document.documentElement;
        dataset.appScreen = '';
        // What `app.html` shows until now. With the same paint, so nothing blinks...
        document.getElementById('first-paint')?.remove();

        return () => {
            delete dataset.appScreen;
        };
    }, []);
}
