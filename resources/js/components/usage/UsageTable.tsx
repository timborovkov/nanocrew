import type { Figures } from '@/lib/types';
import { count, spend } from '@/lib/usage';

export interface UsageRow {
    key: string | number;
    name: string;
    detail?: string;
    /** Whether a plan covers all of it. */
    onPlan?: boolean;
    figures: Figures;
}

const COLUMNS: { title: string; show: (row: UsageRow) => string }[] = [
    { title: 'Calls', show: ({ figures }) => count(figures.calls) },
    { title: 'Input', show: ({ figures }) => count(figures.input_tokens) },
    { title: 'Cached', show: ({ figures }) => count(figures.cached_tokens) },
    { title: 'Output', show: ({ figures }) => count(figures.output_tokens) },
    { title: 'Cost', show: ({ figures, onPlan }) => (onPlan ? 'On plan' : spend(figures)) },
];

/** What each nano or model used. On a small screen the figures scroll sideways. */
export default function UsageTable({ heading, rows }: { heading: string; rows: UsageRow[] }) {
    return (
        <div className="overflow-x-auto rounded-xl border">
            <table
                aria-label={`Usage by ${heading.toLowerCase()}`}
                className="w-full text-body [&_:is(td,th)]:px-2 [&_:is(td,th)]:py-2.5 [&_:is(td,th):first-child]:pl-4 [&_:is(td,th):last-child]:pr-4"
            >
                <thead className="text-body-sm text-muted-foreground">
                    <tr>
                        <th scope="col" className="text-left font-medium">
                            {heading}
                        </th>
                        {COLUMNS.map(({ title }) => (
                            <th key={title} scope="col" className="text-right font-medium">
                                {title}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row) => (
                        <tr key={row.key} className="border-t">
                            <th scope="row" className="min-w-36 text-left font-normal">
                                <span className="block wrap-anywhere">{row.name}</span>
                                {row.detail && (
                                    <span className="block text-body-sm text-muted-foreground">
                                        {row.detail}
                                    </span>
                                )}
                            </th>
                            {COLUMNS.map(({ title, show }) => (
                                <td
                                    key={title}
                                    className="text-right whitespace-nowrap tabular-nums"
                                >
                                    {show(row)}
                                </td>
                            ))}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
