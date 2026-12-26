import { Head } from '@inertiajs/react';
import { XIcon } from 'lucide-react';
import { useState } from 'react';

import Intro from '@/components/settings/Intro';
import Segments from '@/components/Segments';
import { Button } from '@/components/ui/button';
import Pause from '@/components/usage/Pause';
import Spent from '@/components/usage/Spent';
import UsageBars from '@/components/usage/UsageBars';
import UsageList from '@/components/usage/UsageList';
import { useLiveProp } from '@/lib/feed';
import type { Spending, UsageReport } from '@/lib/types';
import {
    EVERYTHING,
    answers,
    calls,
    choicesOf,
    count,
    measureOf,
    money,
    mostly,
    pickedIn,
} from '@/lib/usage';
import type { UsageChoices } from '@/lib/usage';

interface Props {
    usage: UsageReport;
    spending: Spending;
}

const RANGES = [
    { value: 'week', label: '7 days' },
    { value: 'month', label: '30 days' },
    { value: 'this_month', label: 'This month' },
    { value: 'all', label: 'All time' },
];

type View = 'nanos' | 'models';

const VIEWS: { value: View; label: string }[] = [
    { value: 'nanos', label: 'Nanos' },
    { value: 'models', label: 'Models' },
];

export default function Usage({ usage, spending }: Props) {
    const [shown, setShown] = useState<UsageChoices>(() => choicesOf(usage));
    const [view, setView] = useState<View>(shown.nano ? 'models' : 'nanos');
    const show = (change: Partial<UsageChoices>) => setShown({ ...shown, ...change });

    useLiveProp('usage', shown);

    return (
        <div className="space-y-8">
            <Head title="Usage" />
            <Intro>What your nanos used, and what it cost you.</Intro>
            {spending.paused && <Pause isPaused />}
            <Spent spending={spending} today={usage.to} />
            <section aria-label="Usage" className="space-y-4">
                <div className="flex flex-wrap items-center gap-2">
                    <Segments
                        label="Dates"
                        value={shown.range}
                        options={RANGES}
                        onChange={(range) => show({ range })}
                    />
                    {pickedIn(usage, shown).map(({ kind, name }) => (
                        <Button
                            key={kind}
                            variant="outline"
                            size="sm"
                            aria-label={`Stop showing only ${name}`}
                            className="max-w-full"
                            onClick={() => show({ [kind]: EVERYTHING })}
                        >
                            <span className="truncate">Only {name}</span>
                            <XIcon />
                        </Button>
                    ))}
                </div>
                <div
                    aria-busy={!answers(usage, shown)}
                    className="space-y-8 transition-opacity aria-busy:opacity-50"
                >
                    {usage.totals.calls === 0 ? (
                        <p className="text-body text-muted-foreground">Nothing used here yet.</p>
                    ) : (
                        <Report usage={usage} view={view} onView={setView} onShow={show} />
                    )}
                </div>
            </section>
            {!spending.paused && <Pause isPaused={false} />}
        </div>
    );
}

interface ReportProps {
    usage: UsageReport;
    view: View;
    onView: (view: View) => void;
    onShow: (change: Partial<UsageChoices>) => void;
}

function Report({ usage, view, onView, onShow }: ReportProps) {
    const { totals, models, nanos } = usage;
    const measure = measureOf(totals);

    return (
        <>
            <UsageBars usage={usage} measure={measure} />
            <section aria-labelledby="where" className="space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <h2 id="where" className="text-heading3 font-medium">
                        Where it went
                    </h2>
                    <Segments label="By" value={view} options={VIEWS} onChange={onView} />
                </div>
                {view === 'nanos' ? (
                    <UsageList
                        key="nanos"
                        label="Usage by nano"
                        measure={measure}
                        rows={nanos.map((nano) => ({
                            key: nano.id ?? nano.name,
                            name: nano.name,
                            detail: `${calls(nano)}, ${mostly(nano.models)}`,
                            figures: nano,
                            onPick:
                                nano.id === null || usage.nano !== null
                                    ? undefined
                                    : () => {
                                          onShow({ nano: String(nano.id) });
                                          onView('models');
                                      },
                        }))}
                    />
                ) : (
                    <UsageList
                        key="models"
                        label="Usage by model"
                        measure={measure}
                        rows={models.map((model) => ({
                            key: model.key,
                            name: model.model,
                            detail: `${calls(model)}, ${model.provider}`,
                            onPlan: model.on_plan,
                            figures: model,
                            onPick:
                                usage.model === null
                                    ? () => {
                                          onShow({ model: model.key });
                                          onView('nanos');
                                      }
                                    : undefined,
                        }))}
                    />
                )}
            </section>
            <div className="space-y-2 text-body-sm text-muted-foreground">
                {totals.plan_value > 0 && (
                    <p>
                        Your ChatGPT plan covered use that would have cost about{' '}
                        {money(totals.plan_value)} with an API key.
                    </p>
                )}
                {totals.unpriced > 0 && (
                    <p>
                        The cost of {count(totals.unpriced)}{' '}
                        {totals.unpriced === 1 ? 'call' : 'calls'} isn’t known, so + or — stands in
                        for it. New calls get a cost within a minute or two, and models too new for
                        the price list can take some days. Your own server’s never do.
                    </p>
                )}
                <p>
                    Costs are estimates from public prices, so your provider’s bill can differ. Days
                    are in UTC.
                </p>
            </div>
        </>
    );
}
