import type { Memory, Tidied } from '@/lib/types';

interface Item {
    memory: Memory;
    /** Whether it was deleted while someone was editing it. */
    gone: boolean;
}

/** What to list: the entries that match, and the ones being edited whatever happens to them. */
export function listMemories(memories: Memory[], query: string, editing: Memory[]): Item[] {
    const ids = new Set(editing.map(({ id }) => id));
    const saved = new Set(memories.map(({ id }) => id));
    const shown = new Set([...searchMemories(memories, query).map(({ id }) => id), ...ids]);
    const gone = editing.filter(({ id }) => !saved.has(id));

    return searchMemories([...memories.filter(({ id }) => shown.has(id)), ...gone], '').map(
        (memory) => ({ memory, gone: !saved.has(memory.id) }),
    );
}

/** The entries with every word of the query, newest first. */
export function searchMemories(memories: Memory[], query: string): Memory[] {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);

    return memories
        .filter(({ text }) => {
            const lower = text.toLowerCase();

            return words.every((word) => lower.includes(word));
        })
        .toSorted((a, b) => b.updated_at.localeCompare(a.updated_at) || b.id - a.id);
}

/** What a tidying did, in a few words. */
export function whatChanged(changes: Tidied[]): string {
    const count = (is: (change: Tidied) => boolean) => changes.filter(is).length;
    const forgotten = changes
        .filter(({ after }) => after === null)
        .reduce((sum, { before }) => sum + before.length, 0);
    const parts = [
        [count(({ before, after }) => after !== null && before.length > 1), 'merged'],
        [count(({ before, after }) => after !== null && before.length === 1), 'rewritten'],
        [forgotten, 'forgotten'],
    ] as const;

    return parts
        .filter(([number]) => number > 0)
        .map(([number, what]) => `${number} ${what}`)
        .join(', ');
}
