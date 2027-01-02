import { router } from '@inertiajs/react';

import { changedLinesOf } from '@/lib/pulls';
import type { ChangedLine } from '@/lib/pulls';
import { formKey } from '@/lib/records';
import { inBackground, orSay } from '@/lib/saves';
import type { Changes, CommentedLines, PullRequest } from '@/lib/types';

/** How many go in one message. The server has the same limit, in `pull_comments.rs`. */
export const MAX_COMMENTS = 50;

/** Rows of a file's changes, by their place among them. The last one is in it too. */
export interface Rows {
    from: number;
    to: number;
}

/** The lines that a comment is about, as someone saw them. */
export interface Lines extends Pick<CommentedLines, 'path' | 'lines' | 'removed' | 'code'> {
    /** The commit they saw them at. */
    commit: string;
}

/** A comment that isn't sent yet. */
export interface PullComment {
    key: string;
    text: string;
    /** What it's about, if that isn't all of it. */
    about?: Lines;
}

/** What someone wrote about a pull request and didn't send yet. */
export interface PullDraft {
    comments: PullComment[];
    /** What's in the field, and what that's about. */
    text: string;
    about?: Lines;
}

export const NOTHING: PullDraft = { comments: [], text: '' };

const SIGNS: Record<ChangedLine['kind'], string> = { added: '+', removed: '-', same: ' ', gap: '' };

/** From one row to another, as far as nothing is left out between them. */
export function rowsTo(lines: ChangedLine[], start: number, end: number): Rows {
    const step = end < start ? -1 : 1;
    let last = start;

    while (last !== end && lines[last + step] && lines[last + step]?.kind !== 'gap') {
        last += step;
    }

    return { from: Math.min(start, last), to: Math.max(start, last) };
}

const codeOf = (lines: ChangedLine[]) =>
    lines.map(({ kind, text }) => `${SIGNS[kind]}${text}`).join('\n');

/** What's in these rows, as a comment keeps it. */
export function linesAt(
    path: string,
    commit: string,
    lines: ChangedLine[],
    { from, to }: Rows,
): Lines {
    const rows = lines.slice(from, to + 1);
    const range = (isRemoved: boolean): [number, number] | null => {
        const numbers = rows
            .filter(({ kind }) => (kind === 'removed') === isRemoved)
            .flatMap(({ number }) => number ?? []);

        return numbers.length > 0 ? [Math.min(...numbers), Math.max(...numbers)] : null;
    };

    return { path, commit, lines: range(false), removed: range(true), code: codeOf(rows) };
}

/** Where the lines are in what a file changes by now. The same ones can be there twice, so the nearest count. */
export function rowsOf(lines: ChangedLine[], about: Lines): Rows | undefined {
    const wanted = about.code.split('\n');
    const first = (about.lines ?? about.removed)?.[0] ?? 0;
    let best: { at: number; away: number } | undefined;

    for (let at = 0; at + wanted.length <= lines.length; at += 1) {
        const rows = lines.slice(at, at + wanted.length);

        if (rows.every((row, index) => row.kind !== 'gap' && codeOf([row]) === wanted[index])) {
            const found = linesAt(about.path, about.commit, rows, { from: 0, to: rows.length });
            const away = Math.abs(((found.lines ?? found.removed)?.[0] ?? 0) - first);

            if (!best || away < best.away) {
                best = { at, away };
            }
        }
    }

    return best && { from: best.at, to: best.at + wanted.length - 1 };
}

/** A comment with where its lines are now. Without `rows`, they aren't among the changes on screen. */
export interface Placed extends PullComment {
    rows?: Rows;
}

/** Find the lines again, because they may have moved with a new commit. Gone ones stay as someone saw them. */
export function placed<T extends { about?: Lines }>(
    comment: T,
    changes: Extract<Changes, { kind: 'files' }>,
): T & { rows?: Rows } {
    const { about } = comment;
    const file = changes.files.find(({ path }) => path === about?.path);

    if (!about || !file?.lines || !changes.head) {
        return comment;
    }

    const lines = changedLinesOf(file.lines);
    const rows = rowsOf(lines, about);

    return rows
        ? { ...comment, about: linesAt(file.path, changes.head, lines, rows), rows }
        : comment;
}

/** How much more there is of some code than is shown, such as "1 more line". */
export const moreLines = (count: number) => `${count} more ${count === 1 ? 'line' : 'lines'}`;

const ranged = ([from, to]: [number, number], name: string) =>
    from === to ? `${name} ${from}` : `${name}s ${from}–${to}`;

/** Which lines they are, such as "lines 4–6". What was removed has the numbers from before. */
export function nameOfLines({ lines, removed }: Pick<CommentedLines, 'lines' | 'removed'>): string {
    return [lines && ranged(lines, 'line'), removed && ranged(removed, 'removed line')]
        .filter(Boolean)
        .join(' and ');
}

/** `forgetDrafts` takes along what begins like this. */
const draftName = (pull: number) => `draft-pull-${pull}`;

/** It lasts as long as this tab, so a reload takes nothing away. Only lines with a comment are in it. */
export function readPullDraft(pull: number): PullDraft {
    try {
        const kept = sessionStorage.getItem(draftName(pull));

        return kept ? { ...NOTHING, ...(JSON.parse(kept) as Partial<PullDraft>) } : NOTHING;
    } catch {
        return NOTHING;
    }
}

export function keepPullDraft(pull: number, draft: PullDraft): void {
    try {
        if (draft.comments.length > 0 || draft.text.trim()) {
            sessionStorage.setItem(draftName(pull), JSON.stringify(draft));
        } else {
            sessionStorage.removeItem(draftName(pull));
        }
    } catch {
        // Without permission or room for it, it only lasts as long as the panel is open...
    }
}

/** All that can go by now, with what's in the field, because they'd miss it otherwise. */
export function readyToSend({ comments, text, about }: PullDraft): PullDraft {
    const all = [...comments, { key: formKey(), text, about }];

    return {
        comments: all.flatMap((one) =>
            one.text.trim() ? [{ ...one, text: one.text.trim() }] : [],
        ),
        text: '',
        // Without any words, they may still want to write about these lines...
        ...(about && !text.trim() && { about }),
    };
}

/** Why it wasn't sent yet, where that's up to them. */
export type Doubt = { kind: 'changed' } | { kind: 'unknown'; text: string };

interface Ways {
    onSent: () => void;
    onDoubt: (doubt: Doubt) => void;
    onProblem: (problem?: string) => void;
    onFinish: () => void;
}

/** All of it as one message. `seen` is the latest commit they know of, or nothing if they don't mind. */
export function sendComments(
    pull: PullRequest,
    group: number | undefined,
    comments: PullComment[],
    seen: string | undefined,
    { onSent, onDoubt, onProblem, onFinish }: Ways,
): void {
    const range = (lines: [number, number] | null) => lines && { from: lines[0], to: lines[1] };

    router.post(
        `/pull-requests/${pull.id}/comments`,
        {
            message: comments
                .flatMap(({ about, text }) => (about ? [] : [text.trim()]))
                .join('\n\n'),
            comments: comments.flatMap(({ about, text }) =>
                about
                    ? [
                          {
                              ...about,
                              text: text.trim(),
                              lines: range(about.lines),
                              removed: range(about.removed),
                          },
                      ]
                    : [],
            ),
            ...(seen && { seen }),
            ...(group && { group }),
        },
        {
            ...inBackground,
            preserveUrl: true,
            only: ['chat', 'groupChat', 'pull'],
            ...orSay(onProblem),
            onStart: () => onProblem(undefined),
            onSuccess: onSent,
            onError: ({ changed, unknown, ...others }) => {
                if (changed) {
                    onDoubt({ kind: 'changed' });
                } else if (unknown) {
                    onDoubt({ kind: 'unknown', text: unknown });
                } else {
                    onProblem(Object.values(others)[0]);
                }
            },
            onFinish,
        },
    );
}
