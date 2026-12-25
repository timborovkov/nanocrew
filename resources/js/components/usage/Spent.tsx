import LimitDialog from '@/components/usage/LimitDialog';
import { Progress } from '@/components/ui/progress';
import { left } from '@/lib/spending';
import type { Spending } from '@/lib/types';
import { monthOf, money, nextMonth } from '@/lib/usage';

/** What someone's nanos spent this month, and what's left of the limit. */
export default function Spent({ spending, today }: { spending: Spending; today: string }) {
    const { limit, spent } = spending;
    const rest = limit === null ? undefined : left(spent, limit);

    return (
        <section aria-labelledby="spent" className="space-y-3">
            <div className="flex items-center justify-between gap-4">
                <div>
                    <h2 id="spent" className="text-body-sm text-muted-foreground">
                        Spent in {monthOf(today)}
                    </h2>
                    <p className="text-heading1 font-semibold tabular-nums">{money(spent)}</p>
                </div>
                <LimitDialog limit={limit} />
            </div>
            {rest && (
                <div className="space-y-2">
                    <Progress aria-label={`Spent. ${rest.text}`} value={rest.percent} />
                    <p className="flex flex-wrap justify-between gap-x-4 text-body-sm text-muted-foreground">
                        <span>{rest.text}</span>
                        <span>Starts again on {nextMonth(today)}</span>
                    </p>
                </div>
            )}
        </section>
    );
}
