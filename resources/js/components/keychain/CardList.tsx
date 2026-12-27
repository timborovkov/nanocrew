import { router } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import CardDialog from '@/components/keychain/CardDialog';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { endsWith, whoMayPay } from '@/lib/payments';
import type { SavedCard } from '@/lib/payments';
import { ifOffline } from '@/lib/saves';
import type { Pickable } from '@/lib/types';

/** The payment cards someone keeps for their nanos. */
export default function CardList({ cards, nanos }: { cards: SavedCard[]; nanos: Pickable[] }) {
    const [open, setOpen] = useState<SavedCard | 'new'>();
    const [problem, setProblem] = useState<string>();

    return (
        <section className="mt-10 space-y-4">
            <div className="space-y-1">
                <h2 className="text-body font-medium">Payment cards</h2>
                <p className="text-body-sm text-muted-foreground">
                    With one of these, a nano can fill in a card at a checkout. You say yes to every
                    payment, in every mode, and the nano never sees the number. Only shops with the
                    card fields on their own page work. Elsewhere you pay in the nano’s browser
                    yourself.
                </p>
            </div>
            <Problem text={problem} />
            {cards.length > 0 && (
                <ul className="divide-y overflow-hidden rounded-xl border">
                    {cards.map((card) => (
                        <CardRow
                            key={card.id}
                            card={card}
                            nanos={nanos}
                            onChange={() => setOpen(card)}
                            onProblem={setProblem}
                        />
                    ))}
                </ul>
            )}
            <Button variant="outline" onClick={() => setOpen('new')}>
                <PlusIcon /> New card
            </Button>
            {open && (
                <CardDialog
                    card={open === 'new' ? undefined : open}
                    onClose={() => setOpen(undefined)}
                />
            )}
        </section>
    );
}

interface RowProps {
    card: SavedCard;
    nanos: Pickable[];
    onChange: () => void;
    onProblem: (problem: string | undefined) => void;
}

function CardRow({ card, nanos, onChange, onProblem }: RowProps) {
    function remove() {
        onProblem(undefined);
        router.delete(`/settings/payment-cards/${card.id}`, {
            preserveScroll: true,
            ...ifOffline(onProblem),
        });
    }

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
            <div className="min-w-48 flex-1">
                <p className="text-body font-medium wrap-anywhere">{card.name}</p>
                <p className="text-body-sm wrap-anywhere">{endsWith(card)}</p>
                {card.expired && (
                    <p className="text-body-sm text-warning">
                        It’s past its date, or can’t be read any more. Enter it again.
                    </p>
                )}
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    {whoMayPay(card, nanos)}
                </p>
            </div>
            <div className="flex gap-2">
                <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Change the card ${card.name}`}
                    onClick={onChange}
                >
                    Change
                </Button>
                <ConfirmButton
                    label="Delete"
                    size="sm"
                    title={`Delete the card ${card.name}?`}
                    action="Delete"
                    onConfirm={remove}
                >
                    Nanos can’t pay with it any more. A site where one paid may have kept it, so
                    look there too.
                </ConfirmButton>
            </div>
        </li>
    );
}
