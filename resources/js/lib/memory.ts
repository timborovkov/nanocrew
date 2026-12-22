import type { Memory } from '@/lib/types';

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
