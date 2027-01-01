import type { Line as Shown } from '@/lib/activity';
import { cardStatus, currentEntries, isPassing, newestDraft, ownCards } from '@/lib/chat';
import { addressed } from '@/lib/mentions';
import type { Reply } from '@/lib/replies';
import { hasOwnAtWork, subagentStatus } from '@/lib/subagents';
import type { Answer } from '@/lib/announce';
import { listNames } from '@/lib/teamwork';
import type { Card, Draft, GroupChat, Line, Seated } from '@/lib/types';

/** Everything to show in a group: what's saved, then what each nano is writing right now. */
export function currentLines(
    chat: GroupChat,
    draftOf: (nanoId: number) => Draft | undefined,
): Line[] {
    const lines = new Map(chat.lines.map((line) => [line.key, line]));

    for (const member of chat.members.filter(({ working }) => working)) {
        const saved = chat.lines.filter(({ nano_id }) => nano_id === member.id);
        const known = new Set(saved.map(({ key }) => key));

        const draft = newestDraft(member.draft, draftOf(member.id));
        // A run the page doesn't know yet has only just started...
        const mayPass = chat.runs[draft.run_id ?? '']?.may_pass ?? true;
        const isHidden = (text: string) =>
            text.trim() === '' || (mayPass && isPassing(text, chat.pass));

        for (const entry of currentEntries({ entries: saved, draft }, undefined)) {
            if (entry.kind === 'said' && !entry.at && isHidden(entry.text)) {
                continue;
            }

            // Its line is there already, and a new one like it would only be drawn again...
            if (saved.some((line) => line === entry)) {
                continue;
            }

            const key = known.has(entry.key) ? entry.key : `${member.id}-${entry.key}`;

            lines.set(key, {
                ...entry,
                key,
                nano_id: member.id,
                author: member.name,
                recipients: [],
            });
        }
    }

    return [...lines.values()];
}

/** Everything a group needs someone for, oldest first. */
export function cardsOf(members: Seated[]): Card[] {
    return members
        .flatMap(({ cards }) => cards)
        .toSorted((one, other) => one.message_id - other.message_id);
}

/** The nano behind each line that's shown, by the line's key. What people wrote has none. */
export function nanosOf(shown: Shown[], lines: Line[], members: Seated[]): Map<string, number> {
    const byEntry = new Map(lines.map(({ key, nano_id: id }) => [key, id]));
    const byRun = new Map(
        lines.flatMap((line) => (line.kind === 'used' ? [[line.run_id, line.nano_id]] : [])),
    );
    const asker = (message: string) =>
        members.find(({ cards }) => cards.some(({ message_id: id }) => `${id}` === message))?.id;

    const find = (line: Shown) => {
        switch (line.kind) {
            case 'card':
                return asker(`${line.card.message_id}`);
            case 'fold':
                return byRun.get(line.runId);
            case 'pull':
                return byRun.get(line.pull.run_id);
            case 'used':
                // A step that waits may be older than what the page has...
                return byEntry.get(line.use.key) ?? asker(line.use.key.split('-')[0] ?? '');
            case 'gap':
                return undefined;
            default:
                return byEntry.get(line.entry.key);
        }
    };

    return new Map(
        shown.flatMap((line) => {
            const id = find(line);

            return typeof id === 'number' ? [[line.key, id]] : [];
        }),
    );
}

/** The nanos at work that have nothing on screen yet to show for it. */
export function thinking(members: Seated[], lines: Line[]): Seated[] {
    const writing = new Set(
        lines.flatMap((line) => (line.kind === 'said' && !line.at ? [line.nano_id] : [])),
    );

    return members.filter(({ id, working }) => working && !writing.has(id));
}

/** Who the message being written will go to, unless that's everyone. */
export function goesTo(
    text: string,
    picked: number[],
    { members, asking }: Pick<GroupChat, 'members' | 'asking'>,
    replies: Pick<Reply, 'nano'>[] = [],
): Seated[] {
    if (text.trim() === '') {
        return [];
    }

    const named = addressed(text, picked, members);

    // Without a name, it's for whoever they answer, as in `groups.rs`...
    const here = members.filter(({ archived }) => !archived).map(({ id }) => id);
    const quoted = here.filter((id) => replies.some(({ nano }) => nano === id));
    const next = asking === null ? [] : [asking];

    // An archived nano can be named, but gets nothing...
    return some(named ?? (quoted.length > 0 ? quoted : next), members).filter(
        ({ archived }) => !archived,
    );
}

/** Who a message names that can't be only for people, in words. */
export function namedIn(text: string, picked: number[], members: Seated[]): string | undefined {
    const named = new Set(addressed(text, picked, members));

    if (named.size === 0) {
        return undefined;
    }

    return members.every(({ id }) => named.has(id))
        ? 'every nano'
        : listNames(members.filter(({ id }) => named.has(id)).map(({ name }) => name));
}

/** Who a message went to, unless that was everyone. */
export function sentTo(line: Line, members: Seated[]): Seated[] {
    return some(line.recipients, members);
}

function some(wanted: number[], members: Seated[]): Seated[] {
    const ids = new Set(wanted);
    const recipients = members.filter(({ id }) => ids.has(id));
    const isEveryone = members.every(({ id, archived }) => archived || ids.has(id));

    return isEveryone ? [] : recipients;
}

/** The nanos someone wants to add to a group and take out of it. */
interface Reseating {
    join: number[];
    leave: number[];
}

/**
 * Who is in the group once that's saved. The group may have changed meanwhile, and a nano that's
 * in neither list is gone.
 */
export function seatedAfter(members: number[], crew: number[], { join, leave }: Reseating) {
    const [seated, here, leaving] = [new Set(members), new Set(crew), new Set(leave)];

    return [
        ...members.filter((id) => !leaving.has(id)),
        ...join.filter((id) => here.has(id) && !seated.has(id)),
    ];
}

/** What to change to get from these members to those. */
export function reseat(members: number[], wanted: number[]): Reseating {
    const [seated, staying] = [new Set(members), new Set(wanted)];

    return {
        join: wanted.filter((id) => !seated.has(id)),
        leave: members.filter((id) => !staying.has(id)),
    };
}

/** Whether something is going on that you can stop, here or elsewhere for this group. */
export function isBusy({ members, teamwork, subagents }: GroupChat): boolean {
    return (
        teamwork.is_own ||
        hasOwnAtWork(subagents) ||
        members.some(({ working, cards }) => working || ownCards(cards).length > 0)
    );
}

export function groupStatus({ members, teamwork, subagents }: GroupChat): string {
    const cards = ownCards(cardsOf(members));

    if (cards.length > 0) {
        return cardStatus(cards);
    }

    const working = members.filter((member) => member.working);

    if (working.length > 0) {
        return working.length > 2
            ? `${working.length} are working`
            : `${listNames(working.map(({ name }) => name))} ${working.length === 1 ? 'is' : 'are'} working`;
    }

    return subagentStatus(subagents) ?? (teamwork.waiting_for.length > 0 ? 'Waiting' : 'Ready');
}

/** The last thing a nano said to everyone. What it wrote on its way there isn't that. */
export function newestAnswer(lines: Line[]): Answer | undefined {
    const line = lines.findLast(
        (one) => one.kind === 'said' && one.by === 'assistant' && one.key.startsWith('message-'),
    );

    return line?.kind === 'said'
        ? { key: line.key, name: line.author ?? '', text: line.text }
        : undefined;
}
