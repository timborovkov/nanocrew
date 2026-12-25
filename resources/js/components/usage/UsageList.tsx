import { ChevronDownIcon } from 'lucide-react';
import { useId, useState } from 'react';

import { Button } from '@/components/ui/button';
import type { Figures } from '@/lib/types';
import { amount, count, input, worth } from '@/lib/usage';
import type { Measure } from '@/lib/usage';

export interface UsageRow {
    key: string | number;
    name: string;
    detail: string;
    /** Whether a plan covers all of it. */
    onPlan?: boolean;
    figures: Figures;
    /** Show nothing else. Left out where it's the only one, or can't be shown alone. */
    onPick?: () => void;
}

interface Props {
    label: string;
    rows: UsageRow[];
    measure: Measure;
}

/** Where it went, each with a bar that compares it with the others. Its figures are inside. */
export default function UsageList({ label, rows, measure }: Props) {
    const most = Math.max(...rows.map(({ figures }) => amount(figures, measure)));

    return (
        <ul aria-label={label} className="-mx-2">
            {rows.map((row) => (
                <Row
                    key={row.key}
                    row={row}
                    measure={measure}
                    percent={most > 0 ? (amount(row.figures, measure) / most) * 100 : 0}
                />
            ))}
        </ul>
    );
}

interface RowProps {
    row: UsageRow;
    measure: Measure;
    percent: number;
}

function Row({ row, measure, percent }: RowProps) {
    const id = useId();
    const [isOpen, setOpen] = useState(false);
    const { name, detail, figures, onPlan, onPick } = row;

    return (
        <li>
            <button
                type="button"
                aria-expanded={isOpen}
                aria-controls={isOpen ? id : undefined}
                onClick={() => setOpen(!isOpen)}
                className="block w-full rounded-lg p-2 text-left outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
            >
                <span className="flex items-baseline justify-between gap-4 text-body">
                    <span className="min-w-0 font-medium wrap-anywhere">{name}</span>
                    <span className="shrink-0 tabular-nums">{worth(figures, measure, onPlan)}</span>
                </span>
                <span
                    aria-hidden="true"
                    className="my-1.5 block h-1 overflow-hidden rounded-full bg-secondary"
                >
                    <span
                        style={{ width: `${percent}%` }}
                        className="block h-full rounded-full bg-(--series-1)"
                    />
                </span>
                <span className="flex items-center justify-between gap-4 text-body-sm text-muted-foreground">
                    <span className="min-w-0 wrap-anywhere">{detail}</span>
                    <ChevronDownIcon
                        className={`size-4 shrink-0 transition-transform ${isOpen ? 'rotate-180' : ''}`}
                    />
                </span>
            </button>
            {isOpen && (
                <div id={id} className="space-y-3 px-2 pt-1 pb-4">
                    <dl className="grid grid-cols-3 gap-3 text-body">
                        <Figure name="Input" value={input(figures)} />
                        <Figure name="Of that cached" value={count(figures.cached_tokens)} />
                        <Figure name="Output" value={count(figures.output_tokens)} />
                    </dl>
                    {onPick && (
                        <Button variant="secondary" size="sm" onClick={onPick}>
                            Show only this
                        </Button>
                    )}
                </div>
            )}
        </li>
    );
}

function Figure({ name, value }: { name: string; value: string }) {
    return (
        <div>
            <dt className="text-body-sm text-muted-foreground">{name}</dt>
            <dd className="tabular-nums">{value}</dd>
        </div>
    );
}
