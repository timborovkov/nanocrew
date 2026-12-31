import { needsHands } from '@/lib/screen';
import type { Line } from '@/lib/activity';
import { codingStatus } from '@/lib/coding-sessions';
import { subagentStatus } from '@/lib/subagents';
import type { Card, Chat, Draft, Entry, Said, ToolUse } from '@/lib/types';

/** What Nanocrew says itself, so that the nano goes on. */
const BY_ITSELF = new Set<Said['trigger']>([
    'call',
    'command',
    'goal',
    'inbox',
    'meeting',
    'recovery',
]);

/** Whether nobody wrote this, neither a person nor a nano. */
export function isByItself(trigger: Said['trigger']): boolean {
    return BY_ITSELF.has(trigger);
}

/** What a message says about how it got here, if nobody typed it here. */
export const SOURCES: Partial<Record<Said['trigger'], string>> = {
    mail: 'By email',
    sms: 'By SMS',
    artifact: 'From an artifact',
};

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
            replies: [],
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

/** The key of the newest message that whoever is looking wrote. */
export function newestOwn(
    entries: readonly Entry[],
    queued: readonly { key: string; writer?: string | null }[] = [],
): string | undefined {
    const own = entries.findLast(
        (entry) =>
            entry.kind === 'said' &&
            entry.by === 'user' &&
            !entry.writer &&
            !entry.routine &&
            !isByItself(entry.trigger),
    );

    return (queued.findLast(({ writer }) => !writer) ?? own)?.key;
}

/**
 * The key of a message that's still on its way to its place, though the chat has it by now. Showing both
 * would double it.
 */
export function landing(
    outgoing: { after?: string } | undefined,
    newest: string | undefined,
): string | undefined {
    return outgoing && newest !== outgoing.after ? newest : undefined;
}

/** Whether the nano is at work with nothing on screen that says so. */
export function isThinking(working: boolean, lines: Line[]): boolean {
    const last = lines.at(-1);

    return (
        working &&
        !lines.some((line) => line.kind === 'said' && !line.entry.at) &&
        !(last?.kind === 'used' && last.running && !last.use.output)
    );
}

/** The keys of the lines where the nano takes over from someone else, or from a note in between. */
export function startsOfTurns(lines: Line[]): Set<string> {
    return new Set(
        lines.flatMap((line, index) =>
            isNanos(line) && !isNanos(lines[index - 1]) ? [line.key] : [],
        ),
    );
}

/** Whether what comes next belongs to the turn the nano is already on. */
export function continuesTurn(lines: Line[]): boolean {
    return isNanos(lines.at(-1));
}

function isNanos(line: Line | undefined): boolean {
    return line?.kind === 'said'
        ? line.entry.by === 'assistant'
        : line !== undefined && ['used', 'fold', 'card', 'pull'].includes(line.kind);
}

/** What waits for whoever is looking. Other people's are only theirs to answer. */
export function ownCards(cards: Card[]): Card[] {
    return cards.filter(({ person }) => person === null);
}

/** What a chat needs its owner for. */
export function cardStatus(cards: Card[]): string {
    return cards.every(({ questions }) => needsHands(questions)) ? 'Needs you' : 'Needs your OK';
}

/** The same for a nano's own chat, without a reply that may turn out to be nothing. */
export function shownEntries(chat: Chat, streamed: Draft | undefined): Entry[] {
    const { run_id: runId } = newestDraft(chat.draft, streamed);
    // A run the page doesn't know yet has only just started...
    const mayPass = chat.runs[runId ?? '']?.may_pass ?? true;

    return currentEntries(chat, streamed).filter(
        (entry) =>
            entry.kind !== 'said' ||
            entry.key !== 'draft' ||
            !mayPass ||
            !isPassing(entry.text, chat.pass),
    );
}

/** How a chat stands, in a word or two. */
export function chatStatus({ cards, working, teamwork, subagents, coding }: Chat): string {
    const own = ownCards(cards);

    if (own.length > 0) {
        return cardStatus(own);
    }

    if (working) {
        return 'Working';
    }

    return (
        subagentStatus(subagents) ??
        codingStatus(coding) ??
        (teamwork.waiting_for.length > 0 ? 'Waiting' : 'Ready')
    );
}

/**
 * Whether what's written so far may turn out to be a nano staying out of it. Only ask it about a run
 * that may pass. `may_be_a_pass` on the server has the same rule, for words that broke off.
 */
export function isPassing(text: string, pass: string): boolean {
    const started = text.replace(/^[\s*_`~#>]+/, '');
    const whole = text.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '');

    return whole === pass || (started !== '' && pass.startsWith(started));
}
