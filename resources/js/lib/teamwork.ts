import type { Entry, Errand, Exchange, Helper, SentFile, Teamwork, ToolUse } from '@/lib/types';

/** One side of what two nanos said to each other, as it shows up in a chat. */
export interface ExchangePart {
    kind: 'sent' | 'received';
    /** The other nano, and its ID unless it's deleted. */
    name: string;
    nanoId: number | null;
    text: string;
    /** The files that went along with it. */
    files: SentFile[];
    /** What became of it, in a word. */
    status: string;
    /** Why there's no answer, if something went wrong. */
    problem?: string | null;
}

const BECAME = { open: 'waiting', answered: 'done', stopped: 'stopped', failed: 'failed' };

/** What an entry has of an exchange with another nano, if it has any. */
export function exchangeIn(entry: Entry, exchanges: Exchange[]): ExchangePart | undefined {
    const find = (id: unknown) => exchanges.find((exchange) => exchange.id === id);

    if (entry.kind === 'used') {
        const sent = entry.tool === 'ask_nano' ? find(outputOf(entry).exchange) : undefined;

        return (
            sent && {
                kind: 'sent',
                name: sent.asked_name,
                nanoId: sent.asked_id,
                text: sent.request,
                files: sent.files,
                status: BECAME[sent.status],
            }
        );
    }

    const received =
        entry.kind === 'said' && entry.by === 'user' ? find(entry.exchange_id) : undefined;

    if (!received || entry.kind !== 'said') {
        return undefined;
    }

    const { asker_name, asker_id, asked_name, asked_id, request, answer, status, problem } =
        received;
    const { files, answer_files: answerFiles } = received;
    const isAnswer = entry.trigger === 'answer';

    return {
        kind: 'received',
        name: isAnswer ? asked_name : asker_name,
        nanoId: isAnswer ? asked_id : asker_id,
        text: isAnswer ? (answer ?? `${asked_name} couldn’t answer.`) : request,
        files: isAnswer ? answerFiles : files,
        status: BECAME[status],
        problem: isAnswer ? problem : null,
    };
}

/** The helpers one call split off. */
export function helpersOf(use: ToolUse, helpers: Helper[]): Helper[] {
    const listed = outputOf(use).helpers;

    if (Array.isArray(listed)) {
        const ids = new Set(listed.map((helper: { helper?: unknown }) => helper?.helper));

        return helpers.filter(({ id }) => ids.has(id));
    }

    // Until it's done only the call's ID links them, and some providers use one again later...
    const called = helpers.filter(({ call_id }) => call_id === use.id);
    const latest = Math.max(...called.map(({ run_id }) => run_id));

    return called.filter(({ run_id }) => run_id === latest);
}

/** Why a chat is quiet while others work for it. */
export function waitingText({ waiting_for: names }: Teamwork): string | undefined {
    return names.length > 0 ? `Waiting for ${listNames(names)}` : undefined;
}

const list = new Intl.ListFormat('en');

export function listNames(names: string[]): string {
    return list.format(names);
}

/** Who a nano needs an answer for, if it isn't for itself. A group the card is in needs no name. */
export function approvalNote(name: string, errand: Errand | null, group?: string): string | null {
    if (!errand) {
        return null;
    }

    const { from, through } = errand;
    const place = errand.group === group ? null : errand.group;

    return `${name} needs this for ${from}${through ? `, through ${through}` : ''}${place ? `, in ${place}` : ''}.`;
}

function outputOf(use: ToolUse): Record<string, unknown> {
    const value = use.output?.value;

    return typeof value === 'object' && value !== null ? (value as Record<string, unknown>) : {};
}
