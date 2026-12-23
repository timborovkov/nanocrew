import { wantsTakeover } from '@/lib/screen';
import type { Card, Chat, Draft, Entry, ToolUse } from '@/lib/types';

/** Everything to show in a chat: what's saved, then what the nano is writing right now. */
export function currentEntries(
    chat: Pick<Chat, 'entries' | 'draft'>,
    streamed: Draft | undefined,
): Entry[] {
    const draft = newestDraft(chat.draft, streamed);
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
            reply_to: null,
        });
    }

    for (const tool of draft.tools) {
        if (!saved.has(tool.id)) {
            entries.push({ ...tool, kind: 'used' });
        }
    }

    return entries;
}

export function newestDraft(loaded: Draft, streamed: Draft | undefined): Draft {
    return streamed && streamed.version > loaded.version ? streamed : loaded;
}

/**
 * Pair saved calls with the same ones in the draft. Some providers use an ID again in a later
 * message, so only the latest call with that ID counts, and only if it isn't clearly another one.
 */
function matchDrafted(entries: Entry[], tools: ToolUse[]): Map<Entry, ToolUse> {
    const matches = new Map<Entry, ToolUse>();

    for (const tool of tools) {
        const latest = entries.findLast((entry) => isFrom(entry, tool));

        if (latest && isSameCall(latest, tool)) {
            matches.set(latest, tool);
        }
    }

    return matches;
}

/** Another run may use the same ID. Chats from before runs were noted don't say whose a call is. */
function isFrom(entry: Entry, { id, run_id }: ToolUse): entry is ToolUse & { kind: 'used' } {
    return entry.kind === 'used' && entry.id === id && [null, run_id].includes(entry.run_id);
}

function isSameCall(saved: ToolUse, drafted: ToolUse): boolean {
    const isOver = saved.output !== null && drafted.output === null;

    // What it says only shows once it's done, so there may be nothing to compare...
    if (saved.private || drafted.private) {
        return !isOver && saved.tool === drafted.tool;
    }

    return !isOver && JSON.stringify(saved.arguments) === JSON.stringify(drafted.arguments);
}

/** What waits for whoever is looking. Other people's are only theirs to answer. */
export function ownCards(cards: Card[]): Card[] {
    return cards.filter(({ person }) => person === null);
}

/** What a chat needs its owner for. */
export function cardStatus(cards: Card[]): string {
    return cards.every(({ questions }) => wantsTakeover(questions)) ? 'Needs you' : 'Needs your OK';
}

/** How a chat stands, in a word or two. */
export function chatStatus({ cards, working, teamwork }: Chat): string {
    const own = ownCards(cards);

    if (own.length > 0) {
        return cardStatus(own);
    }

    if (working) {
        return 'Working';
    }

    return teamwork.waiting_for.length > 0 ? 'Waiting' : 'Ready';
}
