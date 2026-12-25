import { useSyncExternalStore } from 'react';

import { keep, kept } from '@/lib/kept';

export const THEMES = ['system', 'light', 'dark'] as const;

export type Theme = (typeof THEMES)[number];

const listeners = new Set<() => void>();

function read(): Theme {
    const saved = kept('localStorage', 'theme');

    return THEMES.find((theme) => theme === saved) ?? 'system';
}

function apply(): void {
    const theme = read();
    const system = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';

    const shown = theme === 'system' ? system : theme;
    const bar = document.querySelector<HTMLMetaElement>('meta[name=theme-color]');

    document.documentElement.dataset.theme = shown;

    if (bar) {
        // The bar on top of the installed app...
        bar.content = bar.dataset[shown] ?? '';
    }

    listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void): () => void {
    const system = matchMedia('(prefers-color-scheme: light)');

    listeners.add(listener);
    system.addEventListener('change', apply);
    window.addEventListener('storage', apply);

    return () => {
        listeners.delete(listener);
        system.removeEventListener('change', apply);
        window.removeEventListener('storage', apply);
    };
}

/** The chosen theme. The layout uses this too, so the page follows the system as it changes. */
export function useTheme(): [Theme, (theme: Theme) => void] {
    const theme = useSyncExternalStore(subscribe, read, () => 'system' as const);

    return [
        theme,
        (choice) => {
            keep('localStorage', 'theme', choice);
            apply();
        },
    ];
}
