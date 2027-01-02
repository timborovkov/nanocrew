import { router } from '@inertiajs/react';

import { formKey } from '@/lib/records';
import { inBackground, orSay } from '@/lib/saves';
import { columnNumber } from '@/lib/formulas';
import { reveal } from '@/lib/reveal';

/** A part of an artifact that a comment is about. */
export type Spot =
    | { kind: 'words'; quote: string; before: string; after: string }
    /** A cell of a spreadsheet, such as B2. */
    | { kind: 'cell'; sheet: string; cell: string }
    /** A point of a drawing, in percent from its left and its top. */
    | { kind: 'point'; x: number; y: number };

export interface Comment {
    id: number;
    /** The one it answers. */
    parent: number | null;
    /** The version it was written on. Not every guest hears of that. */
    revision: number | null;
    /** What it's about, if that isn't all of it. */
    spot: Spot | null;
    text: string;
    person: string | null;
    nano: string | null;
    /** What someone from outside the space called themselves. */
    guest: string | null;
    at: string;
    /** Whether its nano has to hear of it yet. */
    is_new: boolean;
    is_done: boolean;
    may_delete: boolean;
}

/** All that was said about an artifact, the oldest first. */
export interface ArtifactComments {
    /** Which artifact it's of. */
    page: number;
    all: Comment[];
}

/** A comment with its answers. */
export interface Thread {
    comment: Comment;
    answers: Comment[];
}

/** What a view needs, so people can comment on a part of what it shows. */
export interface Commenting {
    /** Those that aren't done, by the thread's id. */
    marks: Mark[];
    /** The one that's being looked at or written. */
    active?: Spot;
    /** Counts up each time someone asks to see where a comment belongs. */
    asked: number;
    /** Start a comment about this. Without it, they can only read them. */
    onPick?: (spot?: Spot) => void;
    /** Show the comment that belongs there. */
    onOpen: (id: number) => void;
}

export interface Mark {
    id: number;
    spot: Spot;
}

/** The server keeps no more of the words either, in `artifact_comments.rs`. */
const MAX_QUOTE = 1000;
const MAX_AROUND = 60;
export const MAX_COMMENT = 5000;

export const COMMENT_PROPS = ['artifactComments'];

export function threadsOf(all: Comment[]): Thread[] {
    return all
        .filter(({ parent }) => parent === null)
        .map((comment) => ({
            comment,
            answers: all.filter(({ parent }) => parent === comment.id),
        }));
}

/** How many its nano hasn't seen, of those that aren't done. */
export function newIn(threads: Thread[]): number {
    return threads
        .filter(({ comment }) => !comment.is_done)
        .flatMap(({ comment, answers }) => [comment, ...answers])
        .filter(({ is_new: isNew }) => isNew).length;
}

/** Words someone picked, with a little of what's around them. Nothing, if there are none. */
export function wordsSpot(quote: string, before: string, after: string): Spot | undefined {
    // No JSON on the server can hold half an emoji...
    const words = quote.trim().slice(0, MAX_QUOTE).toWellFormed();

    return words
        ? {
              kind: 'words',
              quote: words,
              before: before.slice(-MAX_AROUND).toWellFormed(),
              after: after.slice(0, MAX_AROUND).toWellFormed(),
          }
        : undefined;
}

/** What a frame says that someone selected in it. It's a stranger's word, and only shows before it's sent. */
export function readPicked(picked: unknown): Spot | undefined {
    if (typeof picked !== 'object' || picked === null) {
        return undefined;
    }

    const { quote, before, after } = picked as Record<string, unknown>;

    return typeof quote === 'string' && typeof before === 'string' && typeof after === 'string'
        ? wordsSpot(quote, before, after)
        : undefined;
}

/** What a comment is about, in a few words. */
export function nameOf(spot: Spot): string {
    switch (spot.kind) {
        case 'words':
            return reveal(spot.quote.replace(/\s+/g, ' '));
        case 'cell':
            return `${spot.cell} in ${reveal(spot.sheet)}`;
        case 'point':
            return 'A point in the drawing';
    }
}

/** Where a cell like B2 is, both counting from 0. */
export function cellAt(cell: string): { row: number; column: number } {
    const [, letters = 'A', row = '1'] = /^([A-Z]+)(\d+)$/.exec(cell) ?? [];

    return { row: Number(row) - 1, column: columnNumber(letters) };
}

/** The words of a text without the spaces, and where each letter was. */
interface Bare {
    letters: string;
    places: number[];
}

/** Spaces don't count, because what's selected on a page has others than what's in it. */
export function bareOf(text: string): Bare {
    const places: number[] = [];
    let letters = '';

    for (const { 0: word, index } of text.matchAll(/\S+/g)) {
        letters += word;

        for (let at = 0; at < word.length; at += 1) {
            places.push(index + at);
        }
    }

    return { letters, places };
}

/** Where the words are in a text. The same ones can be there more than once, so what's around them decides. */
export function findWords(
    { letters, places }: Bare,
    { quote, before, after }: Extract<Spot, { kind: 'words' }>,
): { start: number; end: number } | undefined {
    const wanted = withoutSpaces(quote);
    const [start, end] = [withoutSpaces(before), withoutSpaces(after)];
    let best: { at: number; fits: number } | undefined;

    for (
        let at = letters.indexOf(wanted);
        wanted && at >= 0;
        at = letters.indexOf(wanted, at + 1)
    ) {
        const next = at + wanted.length;
        const fits =
            sameAtEnd(letters.slice(Math.max(0, at - start.length), at), start) +
            sameAtStart(letters.slice(next, next + end.length), end);

        if (!best || fits > best.fits) {
            best = { at, fits };
        }
    }

    const first = best && places[best.at];
    const last = best && places[best.at + wanted.length - 1];

    return first === undefined || last === undefined ? undefined : { start: first, end: last + 1 };
}

const withoutSpaces = (text: string) => text.replace(/\s+/g, '');

function sameAtStart(a: string, b: string): number {
    let same = 0;

    while (same < b.length && a[same] === b[same]) {
        same += 1;
    }

    return same;
}

function sameAtEnd(a: string, b: string): number {
    let same = 0;

    while (same < b.length && same < a.length && a.at(-1 - same) === b.at(-1 - same)) {
        same += 1;
    }

    return same;
}

/** Where an artifact's comments are kept. People in its space and its guests each have addresses of their own. */
export interface Place {
    page: number;
    comments: string;
    comment: (id: number) => string;
    requests: string;
}

export const inSpace = (page: number): Place => ({
    page,
    comments: `/pages/${page}/comments`,
    comment: (id) => `/artifact-comments/${id}`,
    requests: `/pages/${page}/comment-requests`,
});

export const asGuest = (page: number): Place => ({
    page,
    comments: `/guest/${page}/comments`,
    comment: (id) => `/guest/${page}/comments/${id}`,
    requests: `/guest/${page}/comment-requests`,
});

export interface NewComment {
    text: string;
    /** Nothing for a guest who only ever has the newest. */
    revision?: number;
    spot?: Spot;
    answers?: number;
    /** From `formKey`, the same each time it's tried. */
    key: string;
}

interface Ways {
    onProblem: (problem?: string) => void;
    onSaved?: () => void;
    onFinish?: () => void;
}

const visit = ({ onProblem, onSaved, onFinish }: Ways) => ({
    ...inBackground,
    preserveUrl: true,
    only: COMMENT_PROPS,
    ...orSay(onProblem),
    onStart: () => onProblem(undefined),
    onSuccess: onSaved,
    onError: (errors: Record<string, string>) => onProblem(Object.values(errors)[0]),
    onFinish,
});

export function addComment(place: Place, { spot, ...comment }: NewComment, ways: Ways): void {
    router.post(place.comments, { ...comment, ...(spot && { spot: partsOf(spot) }) }, visit(ways));
}

/** The server tells the kinds apart by what there is. */
function partsOf({ kind: _, ...parts }: Spot): Record<string, string | number> {
    return parts;
}

export function setDone(place: Place, id: number, done: boolean, ways: Ways): void {
    router.patch(
        place.comment(id),
        { done },
        {
            ...visit(ways),
            optimistic: withComments((all) =>
                all.map((one) => (one.id === id ? { ...one, is_done: done } : one)),
            ),
        },
    );
}

export function removeComment(place: Place, id: number, ways: Ways): void {
    router.delete(place.comment(id), {
        ...visit(ways),
        optimistic: withComments((all) => all.filter((one) => one.id !== id && one.parent !== id)),
    });
}

/** Shows at once, and goes back to what it was if that fails. */
function withComments(change: (all: Comment[]) => Comment[]) {
    return (props: object) => {
        const shown = (props as { artifactComments?: ArtifactComments | null }).artifactComments;

        return { artifactComments: shown && { ...shown, all: change(shown.all) } };
    };
}

/** Have its nano see to all that's new to it. */
export function handOver(place: Place, ways: Ways): void {
    router.post(
        place.requests,
        {},
        { ...visit(ways), only: [...COMMENT_PROPS, 'chat', 'guestChat'] },
    );
}

/** A comment that isn't sent yet. It's still there after someone closed the artifact and came back. */
export interface Draft {
    text: string;
    key: string;
}

const DRAFTS = new Map<string, Draft>();

/** `about` is the comment it answers, or nothing for a new one. */
const draftName = (page: number, about?: number) => `${page}:${about ?? 'new'}`;

export function readDraft(page: number, about?: number): Draft {
    return DRAFTS.get(draftName(page, about)) ?? { text: '', key: formKey() };
}

export function keepDraft(draft: Draft, page: number, about?: number): void {
    if (draft.text.trim()) {
        DRAFTS.set(draftName(page, about), draft);
    } else {
        DRAFTS.delete(draftName(page, about));
    }
}
