import { useSyncExternalStore } from 'react';

import { keep, kept } from '@/lib/kept';

/** Whether something is folded. Saved in this browser, like the theme. */
function foldable(name: string, byDefault: boolean) {
    const listeners = new Set<() => void>();

    function read(): boolean {
        const saved = kept('localStorage', name);

        return byDefault ? saved !== 'shown' : saved === 'folded';
    }

    function notify(): void {
        listeners.forEach((listener) => listener());
    }

    function subscribe(listener: () => void): () => void {
        listeners.add(listener);
        window.addEventListener('storage', notify);

        return () => {
            listeners.delete(listener);

            if (listeners.size === 0) {
                window.removeEventListener('storage', notify);
            }
        };
    }

    function fold(folds: boolean): void {
        keep('localStorage', name, folds ? 'folded' : 'shown');
        notify();
    }

    return { read, subscribe, fold };
}

const toolCalls = foldable('tool-calls', true);

/** The list of nanos beside a page. A phone never folds it, because there it's a page of its own. */
export const sidebar = foldable('sidebar', false);

/** Whether chats fold what a nano did into one line. */
export function useFolding(): [boolean, (folds: boolean) => void] {
    return [useSyncExternalStore(toolCalls.subscribe, toolCalls.read, () => true), toolCalls.fold];
}

export function useSidebarFolded(): boolean {
    return useSyncExternalStore(sidebar.subscribe, sidebar.read, () => false);
}
