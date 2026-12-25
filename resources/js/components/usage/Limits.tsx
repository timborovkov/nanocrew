import { Deferred } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Progress } from '@/components/ui/progress';
import { Skeleton } from '@/components/ui/skeleton';
import { CHATGPT_USAGE } from '@/lib/providers';
import type { Allowance, PlanUse } from '@/lib/types';
import { count, money } from '@/lib/usage';

export interface LimitsProps {
    plans: PlanUse[];
    keys: { id: number; key_hint: string | null }[];
    /** By connection, or null where OpenRouter didn't say. Loads after the page. */
    allowances?: Record<string, Allowance | null>;
}

/** What's left of each plan and key, as far as its provider tells. */
export default function Limits({ plans, keys, allowances }: LimitsProps) {
    if (plans.length === 0 && keys.length === 0) {
        return null;
    }

    return (
        <section aria-labelledby="limits" className="space-y-3">
            <h2 id="limits" className="text-heading3 font-medium">
                What’s left
            </h2>
            {plans.map((plan) => (
                <Card key={plan.id} title="ChatGPT plan" detail={plan.account}>
                    <Amounts
                        amounts={{
                            'Last 5 hours': `${count(plan.five_hours)} tokens`,
                            'Last 7 days': `${count(plan.week)} tokens`,
                            'Last 30 days': `${count(plan.month)} tokens`,
                        }}
                    />
                    <p className="text-body-sm text-muted-foreground">
                        This is what your nanos used. OpenAI doesn’t tell other apps how much of
                        your plan is left.{' '}
                        <a
                            href={CHATGPT_USAGE}
                            target="_blank"
                            rel="noreferrer"
                            className="text-link hover:underline"
                        >
                            See what’s left in ChatGPT
                        </a>
                    </p>
                </Card>
            ))}
            {keys.map((key) => (
                <Card
                    key={key.id}
                    title="OpenRouter"
                    detail={key.key_hint && `Key ending in ${key.key_hint}`}
                >
                    <Deferred data="allowances" fallback={<Skeleton className="h-16 w-full" />}>
                        <KeyAllowance allowance={allowances?.[key.id] ?? null} />
                    </Deferred>
                </Card>
            ))}
        </section>
    );
}

function KeyAllowance({ allowance }: { allowance: Allowance | null }) {
    if (!allowance) {
        return (
            <p className="text-body-sm text-muted-foreground">
                OpenRouter didn’t say what’s left on this key.
            </p>
        );
    }

    const { limit } = allowance;

    return (
        <>
            {limit ? (
                <div className="space-y-2">
                    <div className="flex justify-between gap-4 text-body">
                        <span>
                            {money(limit.left)} left of {money(limit.total)}
                        </span>
                        <span className="text-muted-foreground">
                            {limit.resets ? `Resets ${limit.resets}` : 'Doesn’t reset'}
                        </span>
                    </div>
                    <Progress
                        aria-label="Left on this key"
                        value={limit.total > 0 ? (limit.left / limit.total) * 100 : 0}
                    />
                </div>
            ) : (
                <p className="text-body">This key has no limit.</p>
            )}
            <Amounts
                amounts={{
                    'Spent today': money(allowance.spent_today),
                    'This week': money(allowance.spent_this_week),
                    'This month': money(allowance.spent_this_month),
                }}
            />
        </>
    );
}

function Card(props: { title: string; detail: string | null; children: ReactNode }) {
    return (
        <div className="space-y-3 rounded-xl border p-4">
            <div className="flex flex-wrap items-baseline justify-between gap-x-4">
                <h3 className="text-body font-medium">{props.title}</h3>
                {props.detail && (
                    <p className="truncate text-body-sm text-muted-foreground">{props.detail}</p>
                )}
            </div>
            {props.children}
        </div>
    );
}

function Amounts({ amounts }: { amounts: Record<string, string> }) {
    return (
        <dl className="grid grid-cols-3 gap-3">
            {Object.entries(amounts).map(([label, amount]) => (
                <div key={label}>
                    <dt className="text-body-sm text-muted-foreground">{label}</dt>
                    <dd className="text-body tabular-nums">{amount}</dd>
                </div>
            ))}
        </dl>
    );
}
