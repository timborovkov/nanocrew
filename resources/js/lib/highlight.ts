import { useEffect, useMemo, useSyncExternalStore } from 'react';

import type * as Highlighter from '@/lib/highlighter';

let highlighter: typeof Highlighter | undefined;
const ready = new Set<string>();
const loading = new Map<string, Promise<void>>();
const listeners = new Set<() => void>();

/** What code in a file is written in, going by the file's name. */
export function languageOf(path: string): string {
    const name = path.toLowerCase().split('/').pop() ?? '';

    return /^(dockerfile|containerfile|makefile)\b/.exec(name)?.[0] ?? name.split('.').pop() ?? '';
}

/**
 * Code in coloured pieces, or nothing while it should be plain: its language has no grammar, or the
 * grammar isn't here yet.
 */
export function useHighlight(code: string, language: string): Highlighter.Token[] | undefined {
    const name = code ? language.toLowerCase() : '';
    const isReady = useSyncExternalStore(subscribe, () => ready.has(name));

    useEffect(() => {
        void load(name);
    }, [name]);

    return useMemo(
        () => (isReady ? highlighter?.tokenize(code, name) : undefined),
        [isReady, code, name],
    );
}

/**
 * Split code that's still being written into its finished lines and the rest. A line gets its colours
 * once it's finished, because half a string or tag would get others first.
 */
export function finishedLines(code: string): [finished: string, rest: string] {
    const end = code.lastIndexOf('\n') + 1;

    return [code.slice(0, end), code.slice(end)];
}

function subscribe(listener: () => void) {
    listeners.add(listener);

    return () => listeners.delete(listener);
}

function load(name: string): Promise<void> | undefined {
    if (name && !loading.has(name)) {
        loading.set(name, fetchGrammar(name));
    }

    return loading.get(name);
}

async function fetchGrammar(name: string): Promise<void> {
    try {
        highlighter ??= await import('@/lib/highlighter');

        if (await highlighter.prepare(name)) {
            ready.add(name);
            listeners.forEach((listener) => listener());
        }
    } catch {
        // It stays plain, and the next code in this language tries again...
        loading.delete(name);
    }
}
