import { Link, usePage } from '@inertiajs/react';

import LimitField from '@/components/usage/LimitField';
import type { Figures, Nano } from '@/lib/types';
import { count, money, spend, tokens } from '@/lib/usage';

/** What one nano used lately, with a way to see more. */
export default function NanoUsage({
    nano,
    onLimit,
}: {
    nano: Nano;
    onLimit: (limit: number | null) => void;
}) {
    const { nanoUsage, nanoSpent } = usePage<{ nanoUsage: Figures; nanoSpent: number }>().props;

    return (
        <section aria-label="Usage" className="space-y-3">
            <div className="flex items-baseline justify-between">
                <h3 className="text-body-sm font-medium">Usage</h3>
                <Link
                    href={`/settings/usage?nano=${nano.id}&range=month`}
                    className="text-body-sm text-link hover:underline pointer-coarse:-my-3 pointer-coarse:py-3"
                >
                    See all
                </Link>
            </div>
            <p className="text-body text-muted-foreground">
                {nanoUsage.calls === 0
                    ? 'Nothing in the last 30 days.'
                    : `${count(tokens(nanoUsage))} tokens in the last 30 days${worth(nanoUsage)}.`}
            </p>
            <LimitField
                label="Spending limit"
                hint="The most it may spend for you in a month, in dollars."
                limit={nano.spending_limit}
                spent={nanoSpent}
                onSave={onLimit}
            />
        </section>
    );
}

function worth(used: Figures): string {
    const paid = used.cost > 0 ? `, about ${spend(used)}` : '';
    const plan =
        used.plan_value > 0
            ? `${paid ? ' and' : ','} ${money(used.plan_value)} worth on your ChatGPT plan`
            : '';

    return paid + plan;
}
