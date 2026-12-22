import type { Chat, Draft, Entry } from '@/lib/types';

/** Everything to show in a chat: what's saved, then what the nano is writing right now. */
export function currentEntries(chat: Chat, streamed: Draft | undefined): Entry[] {
    const draft = streamed && streamed.version > chat.draft.version ? streamed : chat.draft;
    const drafted = new Map(draft.tools.map((tool) => [tool.id, tool]));
    const saved = new Set<string>();

    const entries = chat.entries.map((entry) => {
        if (entry.kind !== 'used') {
            return entry;
        }

        const newer = drafted.get(entry.id);

        if (!newer) {
            return entry;
        }

        saved.add(entry.id);

        return newer.output && !entry.output ? { ...newer, kind: 'used' as const } : entry;
    });

    // A step's text is saved together with its tool calls, so a saved call means saved text...
    if (draft.text && saved.size === 0) {
        entries.push({
            kind: 'said',
            key: 'draft',
            by: 'assistant',
            text: draft.text,
            trigger: 'message',
            files: [],
        });
    }

    for (const tool of draft.tools) {
        if (!saved.has(tool.id)) {
            entries.push({ ...tool, kind: 'used' });
        }
    }

    return entries;
}
