import { Head } from '@inertiajs/react';
import { useState } from 'react';

import Limits, { type LimitsProps } from '@/components/usage/Limits';
import Spending from '@/components/usage/Spending';
import UsageBars from '@/components/usage/UsageBars';
import UsageFilters from '@/components/usage/UsageFilters';
import UsageTable from '@/components/usage/UsageTable';
import { useLiveProp } from '@/lib/feed';
import type { Spending as SpendingCard, UsageReport } from '@/lib/types';
import { type UsageChoices, answers, choicesOf, count, money, spend, tokens } from '@/lib/usage';

interface Props extends LimitsProps {
    usage: UsageReport;
    spending: SpendingCard;
}

export default function Usage({ usage, spending, ...limits }: Props) {
    const [shown, setShown] = useState<UsageChoices>(() => choicesOf(usage));

    useLiveProp('usage', shown);

    return (
        <div className="space-y-8">
            <Head title="Usage" />
            <Spending spending={spending} />
            <Limits {...limits} />
            <section aria-labelledby="usage" className="space-y-4">
                <div>
                    <h2 id="usage" className="mb-1 text-heading3 font-medium">
                        Usage
                    </h2>
                    <p className="text-body text-muted-foreground">
                        What your nanos used in Nanocrew. Costs are estimates from public prices, so
                        your provider’s bill can differ. Days are in UTC.
                    </p>
                </div>
                <UsageFilters usage={usage} shown={shown} onShow={setShown} />
                <div
                    aria-busy={!answers(usage, shown)}
                    className="space-y-4 transition-opacity aria-busy:opacity-50"
                >
                    {usage.totals.calls === 0 ? (
                        <p className="text-body text-muted-foreground">Nothing used here yet.</p>
                    ) : (
                        <Report usage={usage} />
                    )}
                </div>
            </section>
        </div>
    );
}

function Report({ usage }: { usage: UsageReport }) {
    const { totals, models, nanos } = usage;
    const stats = {
        Calls: count(totals.calls),
        Tokens: count(tokens(totals)),
        'Estimated spend': spend(totals),
    };

    return (
        <>
            <dl className="grid grid-cols-3 gap-3">
                {Object.entries(stats).map(([label, figure]) => (
                    <div key={label} className="rounded-xl border px-4 py-3">
                        <dt className="text-body-sm text-muted-foreground">{label}</dt>
                        <dd className="mt-1 text-heading3 font-medium">{figure}</dd>
                    </div>
                ))}
            </dl>
            {totals.plan_value > 0 && (
                <p className="text-body-sm text-muted-foreground">
                    Your ChatGPT plan covered more use, which would have cost about{' '}
                    {money(totals.plan_value)} with an API key.
                </p>
            )}
            {totals.unpriced > 0 && (
                <p className="text-body-sm text-muted-foreground">
                    The cost of {count(totals.unpriced)} {totals.unpriced === 1 ? 'call' : 'calls'}{' '}
                    isn’t known, so + or — stands in for it. New calls get a cost within a minute or
                    two, and models too new for the price list can take some days. Your own server’s
                    never do.
                </p>
            )}
            <UsageBars usage={usage} />
            <UsageTable
                heading="Model"
                rows={models.map((model) => ({
                    key: model.key,
                    name: model.model,
                    detail: model.provider,
                    onPlan: model.on_plan,
                    figures: model,
                }))}
            />
            <UsageTable
                heading="Nano"
                rows={nanos.map((nano) => ({
                    key: nano.id ?? nano.name,
                    name: nano.name,
                    figures: nano,
                }))}
            />
        </>
    );
}
