import { CircleCheckIcon, CircleXIcon, TriangleAlertIcon } from 'lucide-react';

import { keyed } from '@/lib/pages';
import type { Card } from '@/lib/pages';
import { cn } from '@/lib/utils';

const TONES = {
    good: { icon: CircleCheckIcon, color: 'text-status-working', name: 'Good' },
    warning: { icon: TriangleAlertIcon, color: 'text-warning', name: 'Warning' },
    bad: { icon: CircleXIcon, color: 'text-destructive', name: 'Bad' },
};

export default function PageCards({ cards }: { cards: Card[] }) {
    return (
        <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,10rem),1fr))] gap-3">
            {keyed(cards, ({ label }) => label).map(({ key, item: card }) => {
                const tone = card.tone && TONES[card.tone];

                return (
                    <div
                        key={key}
                        className="flex min-w-0 break-inside-avoid flex-col gap-1 rounded-xl border p-4"
                    >
                        <dt className="text-body-sm break-words text-muted-foreground">
                            {card.label}
                        </dt>
                        <dd className="flex items-start gap-2 text-heading2 font-semibold">
                            <span className="min-w-0 break-words">{card.value}</span>
                            {tone && (
                                <tone.icon
                                    role="img"
                                    aria-label={tone.name}
                                    className={cn('mt-1.5 size-4 shrink-0', tone.color)}
                                />
                            )}
                        </dd>
                        {card.note && (
                            <dd className="text-body-sm break-words text-muted-foreground">
                                {card.note}
                            </dd>
                        )}
                    </div>
                );
            })}
        </dl>
    );
}
