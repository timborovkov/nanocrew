import { useEffect, useState } from 'react';
import type { RefObject } from 'react';

import type * as Highlighter from '@/lib/highlighter';
import { whenIdle } from '@/lib/idle';

let highlighter: typeof Highlighter | undefined;
const loading = new Map<string, Promise<boolean>>();

/** What code in a file is written in, going by the file's name. */
export function languageOf(path: string): string {
    const name = path.toLowerCase().split('/').pop() ?? '';

    return /^(dockerfile|containerfile|makefile)\b/.exec(name)?.[0] ?? name.split('.').pop() ?? '';
}

interface Highlighted {
    name: string;
    /** The code that was read. There may be more of it by now. */
    code: string;
    tokens: Highlighter.Token[];
}

/**
 * Code in coloured pieces, as far as it was read, or nothing while all of it should be plain. It's
 * only read once it comes near the screen, and one block after another, so that a page full of code
 * is there right away.
 */
export function useHighlight(
    code: string,
    language: string,
    place: RefObject<Element | null>,
): Highlighted | undefined {
    const name = code ? language.toLowerCase() : '';
    const isNear = useIsNear(place, name !== '');
    const [last, setLast] = useState<Highlighted>();

    useEffect(() => {
        if (!isNear || !name) {
            return undefined;
        }

        let isWanted = true;
        let callOff = () => {};

        void load(name).then((isReady) => {
            if (isReady && isWanted) {
                callOff = whenIdle(() => {
                    const tokens = highlighter?.tokenize(code, name);
                    setLast(tokens && { name, code, tokens });
                });
            }
        });

        return () => {
            isWanted = false;
            callOff();
        };
    }, [code, name, isNear]);

    return last?.name === name && code.startsWith(last.code) ? last : undefined;
}

/** Whether something has been on the screen, or less than a screen away from it. */
function useIsNear(place: RefObject<Element | null>, matters: boolean): boolean {
    const [isNear, setIsNear] = useState(false);

    useEffect(() => {
        const element = place.current;

        if (!matters || isNear || !element) {
            return undefined;
        }

        const observer = new IntersectionObserver(
            (entries) => setIsNear(entries.some((entry) => entry.isIntersecting)),
            // The margin only counts around the part that scrolls, so say which one that is...
            { root: element.closest('[data-scroller]'), rootMargin: '100% 0px' },
        );
        observer.observe(element);

        return () => observer.disconnect();
    }, [place, matters, isNear]);

    return isNear;
}

/**
 * Split code that's still being written into its finished lines and the rest. A line gets its colours
 * once it's finished, because half a string or tag would get others first.
 */
export function finishedLines(code: string): [finished: string, rest: string] {
    const end = code.lastIndexOf('\n') + 1;

    return [code.slice(0, end), code.slice(end)];
}

/** Get the grammar for a language. Says whether there is one. */
function load(name: string): Promise<boolean> {
    const known = loading.get(name) ?? fetchGrammar(name);
    loading.set(name, known);

    return known;
}

async function fetchGrammar(name: string): Promise<boolean> {
    try {
        highlighter ??= await import('@/lib/highlighter');

        return await highlighter.prepare(name);
    } catch {
        // It stays plain, and the next code in this language tries again...
        loading.delete(name);

        return false;
    }
}
