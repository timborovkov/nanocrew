import { memo } from 'react';

import type { Value } from '@/lib/formulas';
import { columnName, isWrong, shownCell } from '@/lib/sheets';
import type { Sheet } from '@/lib/sheets';
import { cn } from '@/lib/utils';

interface Props {
    /** Counts from 0. */
    row: number;
    width: number;
    /** What its cells come to. Nothing, if it's one of the empty ones at the end. */
    values?: Value[];
    formats: Sheet['formats'];
    /** Which of its cells is chosen, if one is. */
    chosen?: number;
    /** The letters of its cells that have a comment, with spaces between them. */
    commented: string;
    onChoose: (place: { row: number; column: number }) => void;
}

export default memo(SheetRow);

/** One row of a spreadsheet. The first one has the names of the columns, and stays in sight. */
function SheetRow({ row, width, values = [], formats = {}, chosen, commented, onChoose }: Props) {
    const marked = commented.split(' ');
    const isHead = row === 0;

    return (
        <tr className="break-inside-avoid">
            <th
                scope="row"
                className={cn(
                    'sticky left-0 z-10 min-w-10 border-r border-b bg-card px-2 text-label font-normal text-muted-foreground tabular-nums',
                    isHead && 'top-7 z-20',
                )}
            >
                {row + 1}
            </th>
            {Array.from({ length: width }, (_, column) => {
                const value = values[column] ?? null;
                const isChosen = column === chosen;

                return (
                    <td
                        key={columnName(column)}
                        data-at={`${row}:${column}`}
                        tabIndex={isChosen ? 0 : -1}
                        aria-selected={isChosen}
                        onFocus={() => onChoose({ row, column })}
                        className={cn(
                            'relative h-8 border-r border-b px-2 py-1 align-top outline-none pointer-coarse:h-10',
                            isHead && 'sticky top-7 z-10 bg-card font-medium',
                            typeof value === 'number' &&
                                'text-right whitespace-nowrap tabular-nums',
                            isWrong(value) && 'text-destructive',
                            isChosen && 'inset-ring-2 inset-ring-ring',
                        )}
                    >
                        {marked.includes(columnName(column)) && (
                            <span
                                title="Has a comment"
                                className="absolute top-0 right-0 size-2 bg-primary [clip-path:polygon(0_0,100%_0,100%_100%)] print:hidden"
                            >
                                <span className="sr-only">Has a comment</span>
                            </span>
                        )}
                        <div
                            dir="auto"
                            className={cn(
                                'line-clamp-6 max-w-80 min-w-16 print:line-clamp-none',
                                // Half a number reads as another one...
                                typeof value !== 'number' && 'wrap-anywhere whitespace-pre-wrap',
                            )}
                        >
                            {shownCell(value, isHead ? undefined : formats[columnName(column)])}
                        </div>
                    </td>
                );
            })}
        </tr>
    );
}
