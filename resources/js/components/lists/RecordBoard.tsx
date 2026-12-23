import RecordMenu from '@/components/lists/RecordMenu';
import type { Actions } from '@/components/lists/RecordMenu';
import { columnsOf, shownValue } from '@/lib/records';
import type { ListField, ListRecord, ListView } from '@/lib/records';
import { reveal } from '@/lib/reveal';

interface Props {
    view: ListView;
    records: ListRecord[];
    groupBy: ListField;
    actions?: Actions;
}

/** Cards in columns. A menu moves them, which works by touch and by keyboard too. */
export default function RecordBoard({ view, records, groupBy, actions }: Props) {
    const others = view.fields.filter(({ id }) => id !== groupBy.id);

    return (
        <ul className="flex snap-x gap-3 overflow-x-auto pb-2 print:flex-wrap print:overflow-visible">
            {columnsOf(groupBy, records).map((column) => (
                <li
                    key={column.choice}
                    className="flex w-64 max-w-[80vw] shrink-0 snap-start flex-col gap-2 rounded-xl border bg-card p-2"
                >
                    <h3 className="flex items-center gap-2 px-1 text-body-sm font-medium">
                        <span className="min-w-0 truncate">{reveal(column.choice) || 'None'}</span>
                        <span className="text-muted-foreground tabular-nums">
                            {column.records.length}
                        </span>
                    </h3>
                    <ul className="space-y-2">
                        {column.records.map((record) => (
                            <li
                                key={record.id}
                                className="flex items-start gap-1 rounded-lg border bg-background p-3"
                            >
                                <Card record={record} fields={others} />
                                {actions && (
                                    <div className="-mt-1 -mr-1 print:hidden">
                                        <RecordMenu
                                            record={record}
                                            actions={actions}
                                            moves={groupBy}
                                        />
                                    </div>
                                )}
                            </li>
                        ))}
                    </ul>
                </li>
            ))}
        </ul>
    );
}

function Card({ record, fields }: { record: ListRecord; fields: ListField[] }) {
    const [first, ...rest] = fields.filter(({ id }) => record.values[id]);

    return (
        <div className="min-w-0 flex-1 space-y-1 text-body break-words">
            {first && <p className="font-medium">{shownValue(first, record.values[first.id])}</p>}
            {rest.map((field) => (
                <p key={field.id} className="line-clamp-4 text-body-sm">
                    <span className="text-muted-foreground">{reveal(field.name)} </span>
                    {shownValue(field, record.values[field.id])}
                </p>
            ))}
        </div>
    );
}
