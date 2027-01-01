import { useState } from 'react';
import type { ClipboardEvent, KeyboardEvent, Ref } from 'react';

import SheetRow from '@/components/artifacts/SheetRow';
import { Button } from '@/components/ui/button';
import type { Value } from '@/lib/formulas';
import { asPasted, columnName, focusCell, MAX_COLUMNS, MAX_ROWS, widthOf } from '@/lib/sheets';
import type { Place, Sheet } from '@/lib/sheets';

/** More would take a browser long to draw. A button shows the next ones. */
const ROWS_AT_ONCE = 300;
/** Empty ones at the end, to write in. */
const MORE_ROWS = 5;

const STEPS: Record<string, [number, number]> = {
    ArrowUp: [-1, 0],
    ArrowDown: [1, 0],
    ArrowLeft: [0, -1],
    ArrowRight: [0, 1],
};

/** What someone can do in the table itself. */
export interface CellActions {
    onClear: () => void;
    onPaste: (text: string) => void;
    /** Write in the field above, from the start if they typed a letter. */
    onStart: (startsOver: boolean) => void;
}

interface Props {
    ref: Ref<HTMLTableElement>;
    label: string;
    sheet: Sheet;
    values: Value[][];
    place: Omit<Place, 'sheet'>;
    /** The cells that have a comment. */
    commented: Omit<Place, 'sheet'>[];
    onChoose: (place: Omit<Place, 'sheet'>) => void;
    /** Only for whoever may change it. */
    actions?: CellActions;
}

/** The cells, with the letters and numbers that formulas call them by. */
export default function SheetTable(props: Props) {
    const { ref, label, sheet, values, place, commented, onChoose, actions } = props;
    const { row, column } = place;
    const [most, setMost] = useState(ROWS_AT_ONCE);
    const width = Math.min(widthOf(sheet) + (actions ? 1 : 0), MAX_COLUMNS);
    const height = Math.min(sheet.rows.length + (actions ? MORE_ROWS : 0), MAX_ROWS);

    function onKeyDown(event: KeyboardEvent<HTMLTableElement>) {
        if (event.ctrlKey || event.metaKey || event.altKey) {
            return;
        }

        const step = STEPS[event.key];

        if (step) {
            event.preventDefault();
            focusCell(event.currentTarget, row + step[0], column + step[1]);
        } else if (actions) {
            write(event, actions);
        }
    }

    function onCopy(event: ClipboardEvent) {
        // Someone who marked some text wants that...
        if (window.getSelection()?.isCollapsed ?? true) {
            event.preventDefault();
            event.clipboardData.setData('text/plain', asPasted([[values[row]?.[column] ?? null]]));
        }
    }

    function onPaste(event: ClipboardEvent) {
        if (actions) {
            event.preventDefault();
            actions.onPaste(event.clipboardData.getData('text/plain'));
        }
    }

    return (
        <div data-scroller className="min-h-0 flex-1 overflow-auto print:overflow-visible">
            <table
                ref={ref}
                role="grid"
                aria-label={label}
                className="w-max border-separate border-spacing-0 text-body-sm print:w-auto"
                onKeyDown={onKeyDown}
                onCopy={onCopy}
                onPaste={onPaste}
            >
                <thead>
                    <tr>
                        <th className="sticky top-0 left-0 z-30 h-7 min-w-10 border-r border-b bg-card">
                            <span className="sr-only">Row</span>
                        </th>
                        {Array.from({ length: width }, (_, at) => (
                            <th
                                key={columnName(at)}
                                scope="col"
                                className="sticky top-0 z-20 h-7 border-r border-b bg-card px-2 text-center text-label font-normal text-muted-foreground"
                            >
                                {columnName(at)}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {Array.from({ length: Math.min(height, Math.max(most, row + 1)) }, (_, at) => (
                        <SheetRow
                            key={`row ${at + 1}`}
                            row={at}
                            width={width}
                            values={values[at]}
                            formats={sheet.formats}
                            chosen={at === row ? column : undefined}
                            commented={commented
                                .filter((cell) => cell.row === at)
                                .map((cell) => columnName(cell.column))
                                .join(' ')}
                            onChoose={onChoose}
                        />
                    ))}
                </tbody>
            </table>
            {height > most && (
                <Button
                    variant="secondary"
                    size="sm"
                    className="sticky left-3 my-3 print:hidden"
                    onClick={() => setMost(most + ROWS_AT_ONCE)}
                >
                    Show more rows
                </Button>
            )}
        </div>
    );
}

function write(event: KeyboardEvent, { onClear, onStart }: CellActions) {
    if (event.key === 'Enter' || event.key === 'F2') {
        event.preventDefault();
        onStart(false);
    } else if (event.key === 'Delete' || event.key === 'Backspace') {
        event.preventDefault();
        onClear();
    } else if (event.key.length === 1) {
        // The letter itself arrives in the field, because that has the focus by then...
        onStart(true);
    }
}
