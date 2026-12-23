import { isNumeric, keyed } from '@/lib/pages';
import { cn } from '@/lib/utils';

interface Props {
    /** What it's called, for someone who can't see what's around it. */
    name?: string;
    columns: string[];
    rows: string[][];
}

export default function PageTable({ name, columns, rows }: Props) {
    const heads = keyed(columns, (column) => column).map((head) => ({
        ...head,
        numeric: isNumeric(rows, head.index),
    }));

    return (
        <div className="overflow-x-auto rounded-xl border print:overflow-visible">
            <table aria-label={name} className="w-full border-collapse text-body">
                <thead>
                    <tr className="border-b">
                        {heads.map(({ key, item, numeric }) => (
                            <th
                                key={key}
                                scope="col"
                                className={cn(
                                    'px-3 py-2 text-left align-bottom text-body-sm font-medium text-muted-foreground',
                                    numeric && 'text-right',
                                )}
                            >
                                {item}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {keyed(rows, ([first = '']) => first).map((row) => (
                        <tr key={row.key} className="break-inside-avoid border-b last:border-0">
                            {heads.map(({ key, index, numeric }) => (
                                <td
                                    key={key}
                                    dir="auto"
                                    className={cn(
                                        'px-3 py-2 align-top break-words whitespace-pre-wrap',
                                        numeric && 'text-right tabular-nums',
                                    )}
                                >
                                    {row.item[index]}
                                </td>
                            ))}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
