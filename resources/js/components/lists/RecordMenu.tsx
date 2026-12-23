import { ArrowRightIcon, EllipsisIcon, PencilIcon, Trash2Icon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { Can, ListField, ListRecord } from '@/lib/records';
import { reveal } from '@/lib/reveal';

/** What people may do with the records in one part of a page. */
export interface Actions {
    fields: ListField[];
    can: Can[];
    onEdit: (record: ListRecord) => void;
    onSet: (record: ListRecord, field: ListField, value: string) => void;
    onDelete: (record: ListRecord) => void;
}

interface Props {
    record: ListRecord;
    actions: Actions;
    /** On a board, the choice that says which column it's in. */
    moves?: ListField;
}

export default function RecordMenu({ record, actions, moves }: Props) {
    const { can, onEdit, onSet, onDelete } = actions;
    const mayChange = can.includes('change');
    const others = moves?.choices.filter((choice) => choice !== record.values[moves.id]) ?? [];

    if (!mayChange && !can.includes('delete')) {
        return null;
    }

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`More for ${reveal(record.title) || 'this'}`}
                        className="text-muted-foreground"
                    />
                }
            >
                <EllipsisIcon />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-48">
                {mayChange && (
                    <DropdownMenuItem onClick={() => onEdit(record)}>
                        <PencilIcon /> Edit
                    </DropdownMenuItem>
                )}
                {mayChange &&
                    moves &&
                    others.map((choice) => (
                        <DropdownMenuItem key={choice} onClick={() => onSet(record, moves, choice)}>
                            <ArrowRightIcon />
                            <span className="truncate">Move to {reveal(choice)}</span>
                        </DropdownMenuItem>
                    ))}
                {can.includes('delete') && (
                    <DropdownMenuItem variant="destructive" onClick={() => onDelete(record)}>
                        <Trash2Icon /> Delete
                    </DropdownMenuItem>
                )}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
