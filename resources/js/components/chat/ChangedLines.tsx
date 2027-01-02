import { useRef, useState } from 'react';
import type { KeyboardEvent, MouseEvent } from 'react';

import CommentSelected from '@/components/artifacts/CommentSelected';
import type { Placed, Rows } from '@/lib/pull-comments';
import { rowsTo } from '@/lib/pull-comments';
import { changedLinesOf } from '@/lib/pulls';
import type { ChangedLine } from '@/lib/pulls';
import { reveal } from '@/lib/reveal';
import { useSelected } from '@/lib/selection';
import { cn } from '@/lib/utils';

const SIGNS: Record<ChangedLine['kind'], string> = {
    added: '+',
    removed: '−',
    same: ' ',
    gap: ' ',
};

const GROUNDS: Record<ChangedLine['kind'], string> = {
    added: 'bg-status-working/10',
    removed: 'bg-destructive/10',
    same: '',
    gap: 'bg-muted text-muted-foreground',
};

/** What someone can do with the lines of a file. */
export interface LineComments {
    /** Those on this file whose lines are still there. */
    comments: Placed[];
    /** What the comment that's being written is about. */
    active?: Rows;
    onPick: (lines: ChangedLine[], rows: Rows, focuses: boolean) => void;
    onOpen: () => void;
}

interface Props {
    path: string;
    patch: string;
    /** Left out where nobody can send any. */
    commenting?: LineComments;
}

/** What changes in a file. A stranger may have written it, so it's only ever text. */
export default function ChangedLines({ path, patch, commenting }: Props) {
    const lines = changedLinesOf(patch);

    return commenting ? (
        <Commentable path={path} lines={lines} {...commenting} />
    ) : (
        <div className="overflow-x-auto">
            <div className="w-max min-w-full py-1.5 font-mono text-label leading-5">
                {lines.map((line) => (
                    <div
                        key={line.at}
                        className={cn('flex pr-3 whitespace-pre', GROUNDS[line.kind])}
                    >
                        <span aria-hidden="true" className={NUMBER}>
                            {line.number ?? '…'}
                        </span>
                        <Words line={line} />
                    </div>
                ))}
            </div>
        </div>
    );
}

const NUMBER = 'w-12 shrink-0 pr-2 text-right text-faint-foreground select-none';

function Words({ line: { kind, text } }: { line: ChangedLine }) {
    return (
        <>
            <span className="w-5 shrink-0 text-center select-none">{SIGNS[kind]}</span>
            <span data-words>{reveal(text)}</span>
        </>
    );
}

interface CommentableProps extends LineComments {
    path: string;
    lines: ChangedLine[];
}

/** The same with a button at each line, and one for what someone selects. */
function Commentable({ path, lines, comments, active, onPick, onOpen }: CommentableProps) {
    const home = useRef<HTMLDivElement>(null);
    const name = `changes ${path}`;
    const selected = useSelected(name);
    const first = lines.findIndex(({ kind }) => kind !== 'gap');
    /** The line that the keyboard is at, and where it began to take in more. */
    const [at, setAt] = useState(first);
    const [start, setStart] = useState<number>();
    const picked = useRef<Rows>(undefined);
    const extended = start === undefined ? undefined : rowsTo(lines, start, at);
    const marked = extended ?? active;

    function press(event: MouseEvent<HTMLButtonElement>, row: number) {
        const isTouch = (event.nativeEvent as PointerEvent).pointerType === 'touch';
        const isInside = active && row >= active.from && row <= active.to;
        let rows: Rows = { from: row, to: row };

        // With a finger, another line goes along with the first. One that's in it already starts over...
        if (active && !isInside && (event.shiftKey || isTouch)) {
            const more = rowsTo(lines, row < active.from ? active.to : active.from, row);
            rows = row >= more.from && row <= more.to ? more : rows;
        }

        setAt(row);
        setStart(undefined);
        onPick(lines, rows, !isTouch);
    }

    function move(event: KeyboardEvent<HTMLElement>) {
        const step = { ArrowUp: -1, ArrowDown: 1 }[event.key];

        if (step) {
            let next = at + step;

            while (lines[next]?.kind === 'gap') {
                next += step;
            }

            event.preventDefault();

            if (!lines[next]) {
                return;
            }

            if (event.shiftKey) {
                const from = start ?? at;
                const { from: top, to: bottom } = rowsTo(lines, from, next);

                // It ends where lines are left out...
                if (next < top || next > bottom) {
                    return;
                }

                setStart(from);
            } else {
                setStart(undefined);
            }

            setAt(next);
            home.current?.querySelector<HTMLElement>(`[data-row="${next}"] button`)?.focus();
        } else if (event.key === 'Escape' && start !== undefined) {
            event.preventDefault();
            setStart(undefined);
        } else if (event.key === 'Enter' || event.key === ' ') {
            event.preventDefault();
            setStart(undefined);
            onPick(lines, extended ?? { from: at, to: at }, true);
        }
    }

    function remember() {
        picked.current = home.current ? selectedRows(home.current) : undefined;
    }

    function pick() {
        const rows = picked.current ?? (home.current ? selectedRows(home.current) : undefined);
        picked.current = undefined;

        if (rows) {
            getSelection()?.removeAllRanges();
            onPick(lines, rowsTo(lines, rows.from, rows.to), true);
        }
    }

    return (
        <div className="relative">
            <div ref={home} data-selectable={name} className="@container overflow-x-auto">
                <div className="w-max min-w-full py-1.5 font-mono text-label leading-5 pointer-coarse:leading-7">
                    {lines.map((line) => {
                        const { at: row, kind, number } = line;
                        const isMarked = marked && row >= marked.from && row <= marked.to;
                        const isCommented = comments.some(
                            ({ rows }) => rows && row >= rows.from && row <= rows.to,
                        );

                        return (
                            <div key={row} data-row={row}>
                                <div
                                    className={cn(
                                        'flex pr-3 whitespace-pre',
                                        GROUNDS[kind],
                                        // Over the other colour, which still says what changed...
                                        isMarked &&
                                            'bg-linear-to-r from-foreground/12 to-foreground/12',
                                    )}
                                >
                                    {kind === 'gap' ? (
                                        <span aria-hidden="true" className={NUMBER}>
                                            …
                                        </span>
                                    ) : (
                                        <button
                                            type="button"
                                            tabIndex={row === at ? 0 : -1}
                                            aria-label={`Comment on ${kind === 'removed' ? 'removed ' : ''}line ${number}`}
                                            title="Comment on this line. Shift takes in the ones between."
                                            className={cn(
                                                NUMBER,
                                                'cursor-pointer border-s-2 border-transparent outline-none hover:bg-primary/20 hover:text-foreground focus-visible:inset-ring-2 focus-visible:inset-ring-ring',
                                                (isMarked || isCommented) &&
                                                    'border-primary text-foreground',
                                            )}
                                            onClick={(event) => press(event, row)}
                                            onKeyDown={move}
                                        >
                                            {number}
                                        </button>
                                    )}
                                    <Words line={line} />
                                </div>
                                {comments
                                    .filter(({ rows }) => rows?.to === row)
                                    .map(({ key, text }) => (
                                        <button
                                            key={key}
                                            type="button"
                                            data-comment={key}
                                            className="sticky left-0 block w-[100cqi] truncate border-s-2 border-primary bg-card px-3 py-1.5 text-start font-sans text-body-sm outline-none select-none hover:bg-muted focus-visible:inset-ring-2 focus-visible:inset-ring-ring pointer-coarse:py-2"
                                            onClick={onOpen}
                                        >
                                            <span className="sr-only">Your comment: </span>
                                            {text}
                                        </button>
                                    ))}
                            </div>
                        );
                    })}
                </div>
            </div>
            {selected && <CommentSelected place={selected.place} onDown={remember} onPick={pick} />}
        </div>
    );
}

/** The rows that someone selected words in. */
function selectedRows(home: HTMLElement): Rows | undefined {
    const selection = getSelection();

    if (!selection || selection.rangeCount === 0) {
        return undefined;
    }

    const range = selection.getRangeAt(0);
    const rows = [...home.querySelectorAll<HTMLElement>('[data-row]')]
        .filter((row) => {
            const words = row.querySelector('[data-words]');

            return words && hasWordsIn(range, words);
        })
        .map((row) => Number(row.dataset.row));
    const [first, last] = [rows[0], rows.at(-1)];

    return first === undefined || last === undefined ? undefined : { from: first, to: last };
}

/** Three clicks also select the very start of the next line, which doesn't count. */
function hasWordsIn(range: Range, element: Element): boolean {
    if (!range.intersectsNode(element)) {
        return false;
    }

    const part = document.createRange();
    part.selectNodeContents(element);

    if (range.compareBoundaryPoints(Range.START_TO_START, part) > 0) {
        part.setStart(range.startContainer, range.startOffset);
    }

    if (range.compareBoundaryPoints(Range.END_TO_END, part) < 0) {
        part.setEnd(range.endContainer, range.endOffset);
    }

    return part.toString() !== '';
}
