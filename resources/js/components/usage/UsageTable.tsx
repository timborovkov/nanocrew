// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import {
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeader,
    TableRow,
} from '@/components/ui/table';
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

const COLUMNS = ['Calls', 'Input', 'Cached', 'Output', 'Cost'];

export default function UsageTable({ heading, rows }: { heading: string; rows: UsageRow[] }) {
    return (
        <div className="rounded-xl border px-2">
            <Table aria-label={`Usage by ${heading.toLowerCase()}`}>
                <TableHeader>
                    <TableRow className="hover:bg-transparent">
                        <TableHead className="text-muted-foreground">{heading}</TableHead>
                        {COLUMNS.map((column) => (
                            <TableHead key={column} className="text-right text-muted-foreground">
                                {column}
                            </TableHead>
                        ))}
                    </TableRow>
                </TableHeader>
                <TableBody>
                    {rows.map(({ key, name, detail, onPlan, figures }) => (
                        <TableRow key={key} className="hover:bg-transparent">
                            <TableHead
                                scope="row"
                                className="max-w-56 min-w-32 py-2 font-normal whitespace-normal"
                            >
                                <div className="wrap-anywhere">{name}</div>
                                {detail && (
                                    <div className="text-label text-muted-foreground">{detail}</div>
                                )}
                            </TableHead>
                            {[
                                count(figures.calls),
                                count(figures.input_tokens),
                                count(figures.cached_tokens),
                                count(figures.output_tokens),
                                onPlan ? 'On plan' : spend(figures),
                            ].map((figure, column) => (
                                <TableCell
                                    key={COLUMNS[column]}
                                    className="text-right tabular-nums"
                                >
                                    {figure}
                                </TableCell>
                            ))}
                        </TableRow>
                    ))}
                </TableBody>
            </Table>
        </div>
    );
}
