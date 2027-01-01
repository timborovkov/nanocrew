import { useRef, useState } from 'react';
import type { ReactNode } from 'react';

import SheetField from '@/components/artifacts/SheetField';
import SheetTable from '@/components/artifacts/SheetTable';
import Problem from '@/components/Problem';
import Segments from '@/components/Segments';
import { Button } from '@/components/ui/button';
import { workOut } from '@/lib/formulas';
import { reveal } from '@/lib/reveal';
import {
    cellOf,
    columnName,
    focusCell,
    readBook,
    typedAs,
    withCell,
    withPasted,
} from '@/lib/sheets';
import type { Editing } from '@/lib/sheets';
import { useSheetDraft } from '@/lib/use-sheet-draft';

interface Props {
    source: string;
    title: string;
    editing?: Editing;
    /** Its title, if that isn't anywhere else on the screen. */
    heading?: ReactNode;
}

const START = { row: 0, column: 0 };

/** A spreadsheet. What's in the chosen cell is above it, and is changed there. */
export default function SheetView({ source, title, editing, heading }: Props) {
    const { draft, isStale, change, discard, save, isSaving, problem } = useSheetDraft(editing);
    const book = draft?.book ?? readBook(source);
    const [chosen, setChosen] = useState(0);
    const [at, setAt] = useState(START);
    const table = useRef<HTMLTableElement>(null);
    const field = useRef<HTMLTextAreaElement>(null);

    // Its nano may have taken away the one that was open...
    const index = Math.min(chosen, book.sheets.length - 1);
    const sheet = book.sheets[index];
    const values = workOut(book)[index] ?? [];

    if (!sheet) {
        return null;
    }

    const place = { sheet: index, ...at };
    const written = typedAs(sheet.rows[at.row]?.[at.column] ?? null);

    function write(typed: string) {
        if (typed !== written) {
            change(withCell(book, place, cellOf(typed)));
        }
    }

    function start(startsOver: boolean) {
        if (field.current && startsOver) {
            field.current.value = '';
        }

        field.current?.focus();
    }

    return (
        <>
            {heading && <div className="shrink-0 px-5 pt-5 pb-4">{heading}</div>}
            <SheetField
                // Another cell, or another version of it, starts with what's in there...
                key={`${index}:${at.row}:${at.column}:${written}`}
                ref={field}
                name={`${columnName(at.column)}${at.row + 1}`}
                written={written}
                value={values[at.row]?.[at.column] ?? null}
                canEdit={editing !== undefined}
                onWrite={write}
                onDone={(goesOn) => focusCell(table.current, at.row + (goesOn ? 1 : 0), at.column)}
            />
            <SheetTable
                key={index}
                ref={table}
                label={reveal(`${title}, ${sheet.name}`)}
                sheet={sheet}
                values={values}
                place={at}
                onChoose={setAt}
                actions={
                    editing && {
                        onClear: () => write(''),
                        onPaste: (text) => change(withPasted(book, place, text)),
                        onStart: start,
                    }
                }
            />
            {draft && (
                <div className="flex shrink-0 flex-wrap items-center gap-2 border-t bg-card px-4 py-2 text-body print:hidden">
                    <div className="min-w-24 flex-1">
                        <p role="status">
                            {isStale
                                ? 'There’s a newer version. Discard your changes to see it.'
                                : 'Not saved yet'}
                        </p>
                        <Problem text={problem} />
                    </div>
                    <Button variant="ghost" size="sm" disabled={isSaving} onClick={discard}>
                        Discard
                    </Button>
                    <Button size="sm" disabled={isSaving || isStale} onClick={save}>
                        Save
                    </Button>
                </div>
            )}
            {book.sheets.length > 1 && (
                <div className="shrink-0 border-t px-3 py-1.5 print:hidden">
                    <Segments
                        label="Sheet"
                        value={String(index)}
                        options={book.sheets.map(({ name }, number) => ({
                            value: String(number),
                            label: reveal(name),
                        }))}
                        onChange={(next) => {
                            setChosen(Number(next));
                            setAt(START);
                        }}
                    />
                </div>
            )}
        </>
    );
}
