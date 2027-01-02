import { cardOf } from '@/lib/approvals';
import { nanoDeed } from '@/lib/managing';
import { offeredApp } from '@/lib/offers';
import { savedPage } from '@/lib/pages';
import { askedQuestion } from '@/lib/questions';
import { describeTool, givenFiles } from '@/lib/tools';
import type {
    Card,
    Entry,
    HiddenRuns,
    Line as GroupLine,
    PullRequest,
    Question,
    Said,
    ToolUse,
    Work,
} from '@/lib/types';

type Used = Extract<Entry, { kind: 'used' }>;

/** One line of a chat, with a key that stays the same from the first word of it to the last. */
export type Line =
    | { kind: 'said'; key: string; entry: Said }
    | { kind: 'hidden'; key: string; entry: HiddenRuns }
    | {
          kind: 'used';
          key: string;
          use: ToolUse;
          /** Set while its owner has to answer it. */
          asked?: Question;
          /** Whether it waits, for its own answer or another one in its step. */
          waits: boolean;
          /** Whether it may still get a result. */
          running: boolean;
      }
    /** Messages that belong here aren't on the page. */
    | { kind: 'gap'; key: string }
    | { kind: 'card'; key: string; card: Card; held: number }
    | { kind: 'pull'; key: string; pull: PullRequest }
    | { kind: 'fold'; key: string; runId: number; text: string; open: boolean };

interface Options {
    cards: Card[];
    /** How each run went, by its ID. */
    runs: Record<string, Work>;
    /** Whether what a run did is folded once it's over. */
    folds: boolean;
    /** The runs whose calls are all shown. */
    opened: ReadonlySet<number>;
    /** The calls someone is looking into, by their line's key. */
    kept: ReadonlySet<string>;
    /** The keys of the entries that some are missing before. */
    gapsBefore?: ReadonlySet<string>;
    /** Each has its card after what showed it. */
    pulls?: PullRequest[];
}

/**
 * What to show of a chat, in order. The calls of a run fold into one line where the first of them was.
 * Unfolding shows each one in its own place, so what's read out never changes order.
 */
export function linesOf(entries: Entry[], options: Options): Line[] {
    const { cards, runs, folds, opened, kept, gapsBefore, pulls = [] } = options;
    const calls = callsOf(entries);
    const latest = latestCalls(entries);
    const lines: Line[] = [];
    const started = new Set<number>();
    const placed = new Set<Card>();
    const shown = new Set<PullRequest>();

    // A step that waits may be older than what the page has...
    for (const card of cards.filter((card) => !entries.some((entry) => isIn(entry, card)))) {
        placed.add(card);
        lines.push(...card.questions.map((question) => askedIn(card, question)));
        lines.push({ kind: 'card', key: keyOf(card), card, held: 0 });
    }

    for (const [index, entry] of entries.entries()) {
        if (gapsBefore?.has(entry.key)) {
            lines.push({ kind: 'gap', key: `gap-${entry.key}` });
        }

        if (entry.kind === 'said') {
            lines.push({ kind: 'said', key: entry.key, entry });
        } else if (entry.kind === 'hidden') {
            lines.push({ kind: 'hidden', key: entry.key, entry });
        } else {
            const card = cardOf(entry, cards);
            const key = calls.keys.get(entry) ?? entry.key;
            const runId = entry.run_id;
            const run = runId === null ? undefined : runs[runId];
            const running = isAtWork(run);
            const folded =
                folds &&
                !card &&
                !kept.has(key) &&
                !(running && latest.has(entry)) &&
                isPlain(entry);

            if (folded && runId !== null && run) {
                if (!started.has(runId)) {
                    started.add(runId);
                    lines.splice(startOf(lines, runId), 0, {
                        kind: 'fold',
                        key: `fold-${runId}`,
                        runId,
                        text: summary(run, calls.counts.get(runId) ?? 1),
                        open: opened.has(runId),
                    });
                }
            }

            if (!folded || !run || opened.has(runId ?? 0)) {
                lines.push({
                    kind: 'used',
                    key,
                    use: entry,
                    asked: card?.questions.find(({ id }) => id === entry.id),
                    waits: card !== undefined,
                    running,
                });
            }
        }

        for (const pull of pulls.filter((pull) => showed(entry, pull) && !shown.has(pull))) {
            shown.add(pull);
            lines.push({ kind: 'pull', key: `pull-${pull.id}`, pull });
        }

        // Its last call may have a result already, and the card still comes after it...
        const next = entries[index + 1];
        const card = cards.find((card) => isIn(entry, card) && !(next && isIn(next, card)));

        if (card && !placed.has(card)) {
            placed.add(card);
            lines.push({
                kind: 'card',
                key: keyOf(card),
                card,
                held: entries.filter(
                    (other) =>
                        other.kind === 'used' &&
                        cardOf(other, [card]) &&
                        !card.questions.some(({ id }) => id === other.id),
                ).length,
            });
        }
    }

    return lines;
}

/** Your oldest card that has something after it, so it may be out of sight. */
export function passedCard(lines: Line[]): Card | undefined {
    const index = lines.findIndex((line) => line.kind === 'card' && !line.card.person);
    const line = lines[index];

    return line?.kind === 'card' && index < lines.length - 1 ? line.card : undefined;
}

/** One that a coding agent opened belongs to what began the run after it, and any other to its call. */
function showed(entry: Entry, { run_id: runId, call_id: callId }: PullRequest): boolean {
    return callId === null
        ? entry.key === `run-${runId}`
        : entry.kind === 'used' && entry.run_id === runId && entry.id === callId;
}

function keyOf(card: Card): string {
    return `card-${card.message_id}`;
}

/** Whether an entry was saved in the message a card is about. */
function isIn(entry: Entry, card: Card): boolean {
    return entry.key.startsWith(`${card.message_id}-`);
}

function askedIn(card: Card, question: Question): Line {
    const { id, tool, arguments: values } = question;
    const key = `${card.message_id}-${id}`;

    return {
        kind: 'used',
        key,
        use: {
            key,
            id,
            tool,
            run_id: null,
            arguments: values,
            output: null,
            failed: false,
            denied: false,
        },
        asked: question,
        waits: true,
        running: false,
    };
}

/** The line goes above the run's first call, also when that one is always shown. */
function startOf(lines: Line[], runId: number): number {
    const first = lines.findIndex((line) => line.kind === 'used' && line.use.run_id === runId);

    return first === -1 ? lines.length : first;
}

/**
 * How many calls each run made, and a key for each. A call is saved under another key than it was
 * streamed with, and moves when it waited for an answer, so its key comes from its run and its own ID.
 * Some providers use an ID again, so it counts those too.
 */
function callsOf(entries: Entry[]): { counts: Map<number, number>; keys: Map<Used, string> } {
    const counts = new Map<number, number>();
    const keys = new Map<Used, string>();
    const seen = new Map<string, number>();

    for (const entry of entries) {
        if (entry.kind === 'used') {
            const name = `${entry.run_id}/${entry.id}`;
            const times = seen.get(name) ?? 0;

            seen.set(name, times + 1);
            keys.set(entry, `${name}/${times}`);

            if (entry.run_id !== null) {
                counts.set(entry.run_id, (counts.get(entry.run_id) ?? 0) + 1);
            }
        }
    }

    return { counts, keys };
}

/** The last call of each run, unless the same nano said something after it. */
function latestCalls(entries: Entry[]): Set<Entry> {
    const latest = new Map<number, Entry>();

    for (const entry of entries) {
        if (entry.kind === 'used' && entry.run_id !== null) {
            latest.set(entry.run_id, entry);
        } else if (entry.kind === 'said' && entry.by === 'assistant') {
            for (const [runId, call] of latest) {
                if (nanoOf(call) === nanoOf(entry)) {
                    latest.delete(runId);
                }
            }
        }
    }

    return new Set(latest.values());
}

/** Whose entry it is, in a chat with several nanos. */
function nanoOf(entry: Entry): number | null | undefined {
    return 'nano_id' in entry ? (entry as GroupLine).nano_id : undefined;
}

/** Work that others do. What comes of it is still open when the call itself is done. */
const HANDS_OVER = new Set([
    'ask_nano',
    'tell_nano',
    'start_subagent',
    'message_subagent',
    'split_off',
    'start_coding',
    'continue_coding',
]);

/** Whether files went to another nano. A group shows them in a message of their own. */
function gaveAnotherNano({ tool, output }: ToolUse): boolean {
    return (
        tool === 'give_files' &&
        output?.kind === 'json' &&
        typeof (output.value as { to?: unknown } | null)?.to === 'string'
    );
}

/** What was found out about each call. A call that changes is another object (`lib/same.ts`). */
const plain = new WeakMap<ToolUse, boolean>();

/**
 * Whether a call simply went well. Everything else is something its owner should see. Finding out reads all
 * that came of it, and a chat asks for hundreds of calls with every word of a reply.
 */
function isPlain(use: ToolUse): boolean {
    const known = plain.get(use);

    if (known !== undefined) {
        return known;
    }

    const found = wentWell(use);
    plain.set(use, found);

    return found;
}

function wentWell(use: ToolUse): boolean {
    if (
        !use.output ||
        use.failed ||
        use.denied ||
        // Someone else's coding agents have no line here...
        (HANDS_OVER.has(use.tool) && !use.private) ||
        gaveAnotherNano(use) ||
        givenFiles(use, 0) !== undefined ||
        savedPage(use) !== undefined ||
        nanoDeed(use) !== undefined ||
        offeredApp(use) !== undefined ||
        askedQuestion(use) !== undefined ||
        use.layout ||
        use.offered
    ) {
        return false;
    }

    const { exitCode, screenshot, video, made } = describeTool(use);

    return (
        !exitCode &&
        exitCode !== null &&
        [screenshot, video, made].every((shown) => shown === undefined)
    );
}

function isAtWork(run: Work | undefined): boolean {
    return run?.status === 'running' || run?.status === 'queued';
}

const OUTCOMES: Record<Work['status'], string> = {
    queued: 'Working',
    running: 'Working',
    waiting: 'Waiting for an OK',
    steered: 'Done',
    completed: 'Done',
    failed: 'Failed',
    stopped: 'Stopped',
};

/** What a run did, in a few words: “Done, 5 tools, 12s”. */
function summary({ status, worked_ms: worked }: Work, count: number): string {
    const isOver = OUTCOMES[status] !== 'Working';

    return [
        OUTCOMES[status],
        count === 1 ? '1 tool' : `${count} tools`,
        // Runs from before this was measured have no time...
        ...(isOver && worked > 0 ? [duration(worked)] : []),
    ].join(', ');
}

export function duration(milliseconds: number): string {
    const seconds = Math.max(1, Math.round(milliseconds / 1000));
    const [hours, minutes] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60];

    if (hours > 0) {
        return `${hours}h ${minutes}m`;
    }

    return minutes > 0 ? `${minutes}m ${seconds % 60}s` : `${seconds}s`;
}
