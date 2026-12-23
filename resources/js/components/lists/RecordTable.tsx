import RecordMenu from '@/components/lists/RecordMenu';
import type { Actions } from '@/components/lists/RecordMenu';
import { Checkbox } from '@/components/ui/checkbox';
import { isCountable, shownValue } from '@/lib/records';
import type { ListField, ListRecord, ListView } from '@/lib/records';
import { reveal } from '@/lib/reveal';
import { cn } from '@/lib/utils';

interface Props {
    view: ListView;
    actions?: Actions;
    name?: string;
}

/** Rows and columns, or on a phone one block for each record with the names of its fields in it. */
export default function RecordTable({ view: { fields, records, list }, actions, name }: Props) {
    const hasMenu = actions?.can.some((can) => can !== 'add') ?? false;

    if (records.length === 0) {
        return null;
    }

    return (
        <div className="overflow-x-auto rounded-xl border print:overflow-visible">
            <table
                aria-label={name ?? reveal(list?.name ?? '')}
                className="w-full border-collapse text-body max-sm:block"
            >
                <thead className="max-sm:sr-only">
                    <tr className="border-b">
                        {fields.map((field) => (
                            <th
                                key={field.id}
                                scope="col"
                                className={cn(
                                    'px-3 py-2 text-left align-bottom text-body-sm font-medium text-muted-foreground',
                                    isCountable(field) && 'text-right',
                                )}
                            >
                                {reveal(field.name)}
                            </th>
                        ))}
                        {hasMenu && (
                            <th scope="col" className="print:hidden">
                                <span className="sr-only">More</span>
                            </th>
                        )}
                    </tr>
                </thead>
                <tbody className="max-sm:block">
                    {records.map((record) => (
                        <tr
                            key={record.id}
                            className={cn(
                                'relative break-inside-avoid border-b last:border-0 max-sm:block max-sm:py-2',
                                hasMenu && 'max-sm:pr-10',
                            )}
                        >
                            {fields.map((field, index) => (
                                <Cell
                                    key={field.id}
                                    field={field}
                                    record={record}
                                    actions={actions}
                                    isFirst={index === 0}
                                />
                            ))}
                            {hasMenu && actions && (
                                <td className="w-0 px-1 py-1 align-top max-sm:absolute max-sm:top-1 max-sm:right-0 max-sm:w-auto print:hidden">
                                    <RecordMenu record={record} actions={actions} />
                                </td>
                            )}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

interface CellProps {
    field: ListField;
    record: ListRecord;
    actions?: Actions;
    isFirst: boolean;
}

function Cell({ field, record, actions, isFirst }: CellProps) {
    const value = record.values[field.id];
    const mayTick = field.kind === 'yes_no' && actions?.can.includes('change');

    return (
        <td
            dir="auto"
            className={cn(
                'px-3 py-2 align-top break-words whitespace-pre-wrap max-sm:block max-sm:py-0.5',
                isFirst && 'min-w-32 font-medium',
                isCountable(field) && 'tabular-nums sm:text-right',
                field.kind !== 'text' && field.kind !== 'link' && 'sm:whitespace-nowrap',
                !value && !mayTick && 'max-sm:hidden',
            )}
        >
            {!isFirst && (
                <span className="text-body-sm text-muted-foreground sm:hidden">
                    {reveal(field.name)}{' '}
                </span>
            )}
            {mayTick ? (
                <Checkbox
                    aria-label={`${reveal(field.name)}, ${reveal(record.title)}`}
                    className="inline-flex align-middle"
                    checked={value === 'yes'}
                    onCheckedChange={(on) => actions?.onSet(record, field, on ? 'yes' : 'no')}
                />
            ) : (
                shownValue(field, value)
            )}
        </td>
    );
}
