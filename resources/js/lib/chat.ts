import type { Chat, Draft, Entry, ToolUse } from '@/lib/types';

/** Everything to show in a chat: what's saved, then what the nano is writing right now. */
export function currentEntries(chat: Chat, streamed: Draft | undefined): Entry[] {
    const draft = streamed && streamed.version > chat.draft.version ? streamed : chat.draft;
    const drafted = matchDrafted(chat.entries, draft.tools);
    const saved = new Set([...drafted.values()].map(({ id }) => id));

    const entries = chat.entries.map((entry) => {
        if (entry.kind !== 'used') {
            return entry;
        }

        const newer = drafted.get(entry);

        return newer?.output && !entry.output
            ? { ...newer, key: entry.key, kind: 'used' as const }
            : entry;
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

/**
 * Pair saved calls with the same ones in the draft. Some providers use an ID again in a later
 * message, so only the latest call with that ID counts, and only if it isn't clearly another one.
 */
function matchDrafted(entries: Entry[], tools: ToolUse[]): Map<Entry, ToolUse> {
    const matches = new Map<Entry, ToolUse>();

    for (const tool of tools) {
        const latest = entries.findLast((entry) => entry.kind === 'used' && entry.id === tool.id);

        if (latest?.kind === 'used' && isSameCall(latest, tool)) {
            matches.set(latest, tool);
        }
    }

    return matches;
}

function isSameCall(saved: ToolUse, drafted: ToolUse): boolean {
    const isOver = saved.output !== null && drafted.output === null;

    // What it says only shows once it's done, so there may be nothing to compare...
    if (saved.private || drafted.private) {
        return !isOver && saved.tool === drafted.tool;
    }

    return !isOver && JSON.stringify(saved.arguments) === JSON.stringify(drafted.arguments);
}
