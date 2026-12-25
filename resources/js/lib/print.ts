import { useEffect } from 'react';

/** Print on white, whatever the theme is. The browser's own print command does the same. */
export function useLightPrint(): void {
    useEffect(() => {
        const { dataset } = document.documentElement;
        const listening = new AbortController();
        let theme: string | undefined;

        const change = ({ type }: Event) => {
            if (type === 'beforeprint') {
                theme = theme ?? dataset.theme;
                dataset.theme = 'light';
            } else if (theme) {
                dataset.theme = theme;
                theme = undefined;
            }
        };

        for (const type of ['beforeprint', 'afterprint']) {
            window.addEventListener(type, change, { signal: listening.signal });
        }

        return () => listening.abort();
    }, []);
}
