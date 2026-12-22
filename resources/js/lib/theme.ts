import { useSyncExternalStore } from 'react';

export const THEMES = ['system', 'light', 'dark'] as const;

export type Theme = (typeof THEMES)[number];

const listeners = new Set<() => void>();

function read(): Theme {
    const saved = localStorage.getItem('theme');

    return THEMES.find((theme) => theme === saved) ?? 'system';
}

function apply(): void {
    const theme = read();
    const system = matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';

    document.documentElement.dataset.theme = theme === 'system' ? system : theme;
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
            localStorage.setItem('theme', choice);
            apply();
        },
    ];
}
