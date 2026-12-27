import { useForm } from '@inertiajs/react';
import { useId, useState } from 'react';
import type { SubmitEvent } from 'react';

import ChatCard from '@/components/chat/ChatCard';
import { SecretField } from '@/components/connections/SecretFields';
import ConfirmDialog from '@/components/login/ConfirmDialog';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { shortDate } from '@/lib/time';
import { cardId } from '@/lib/jump';
import { siteName } from '@/lib/keychain';
import { endsWith, howItWent, leftOut, said } from '@/lib/payments';
import type { AskedPayment } from '@/lib/payments';
import { reveal } from '@/lib/reveal';
import { ifOffline } from '@/lib/saves';
import type { Card, Nano } from '@/lib/types';
import { useAnswer } from '@/lib/use-answer';
import { useConfirm } from '@/lib/use-confirm';

interface Props {
    nano: Pick<Nano, 'id' | 'name'>;
    card: Card;
    /** Who the nano needs this for, if it isn't for itself. */
    note: string | null;
}

/** A nano that wants to pay. A yes is for this one payment, on the page as it was. */
export default function PaymentCard({ nano, card, note }: Props) {
    const { message_id: messageId, questions: asked } = card;
    const [wanted] = asked;
    const payment = wanted?.payment;
    const amount = said(wanted?.arguments.amount);
    const formId = useId();
    const { answer, sending } = useAnswer(nano.id, messageId, asked);
    const { data, setData, transform, post, processing, errors, reset } = useForm({
        security_code: '',
    });
    const [offline, setOffline] = useState<string>();
    const { confirm, dialog } = useConfirm();
    const busy = sending || processing;
    const isGone = !payment || wanted?.outdated === true;

    function pay() {
        setOffline(undefined);
        transform((form) => ({
            message_id: messageId,
            calls: asked.map(({ id }) => id),
            security_code: form.security_code || null,
        }));
        post(`/nanos/${nano.id}/payments`, {
            preserveScroll: true,
            preserveState: true,
            ...ifOffline(setOffline),
            onSuccess: () => reset(),
        });
    }

    function submit(event: SubmitEvent) {
        event.preventDefault();

        if (payment?.confirm) {
            confirm(pay);
        } else {
            pay();
        }
    }

    // Only the first payment at a site needs that, and what they showed may have run out...
    const { confirm: unconfirmed } = errors as Record<string, string | undefined>;

    return (
        <ChatCard
            id={cardId(messageId)}
            label="Needs your OK"
            title={`Pay ${amount} on ${payment ? siteName(payment.site) : 'this site'}?`}
            actions={
                <>
                    {!isGone && (
                        <Button type="submit" form={formId} disabled={busy}>
                            Pay once
                        </Button>
                    )}
                    <Button
                        variant={isGone ? 'secondary' : 'ghost'}
                        disabled={busy}
                        onClick={(event) => answer(event, false)}
                    >
                        Don’t pay
                    </Button>
                </>
            }
        >
            {note && <p>{note}</p>}
            {payment && (
                <Details
                    payment={payment}
                    amount={amount}
                    nanoName={nano.name}
                    purchase={said(wanted?.arguments.purchase)}
                />
            )}
            {isGone && (
                <p className="text-warning">
                    This card changed or is gone, or {nano.name} may not use it any more.
                </p>
            )}
            {!isGone && (
                <form
                    id={formId}
                    onSubmit={submit}
                    className="mt-3 max-w-sm space-y-4 text-body text-foreground empty:hidden"
                >
                    {payment.wants_code && (
                        <SecretField
                            label="Security code"
                            hint={`The three or four digits on your card. It’s only for this payment and never saved, and ${nano.name} doesn’t see it.`}
                            value={data.security_code}
                            error={errors.security_code}
                            maxLength={4}
                            onChange={(code) => setData('security_code', code)}
                        />
                    )}
                    <Problem text={offline ?? unconfirmed} />
                </form>
            )}
            {payment?.confirm && (
                <ConfirmDialog
                    {...dialog}
                    url="/payments/confirm"
                    why={`You haven’t paid on ${siteName(payment.site)} with a nano before, so show that it’s you first.`}
                    comesBackTo="what waits for your OK"
                    hasPassword={payment.confirm.has_password}
                    hasPasskey={payment.confirm.has_passkey}
                    provider={payment.confirm.provider ?? undefined}
                />
            )}
        </ChatCard>
    );
}

interface DetailsProps {
    payment: AskedPayment;
    amount: string;
    purchase: string;
    nanoName: string;
}

function Details({ payment, amount, purchase, nanoName }: DetailsProps) {
    const more = leftOut(payment.more_amounts);

    return (
        <div className="space-y-3 py-1">
            <p>
                With {reveal(payment.name)}, {endsWith(payment)}
            </p>
            <div>
                <p className="font-medium text-foreground">{nanoName} says</p>
                <p>
                    {amount} for {purchase}
                </p>
            </div>
            <div>
                <p className="font-medium text-foreground">The page says</p>
                {payment.title && <p>{reveal(payment.title)}</p>}
                <ul>
                    {payment.amounts.map((line, at) => (
                        <li key={`${at}-${line}`}>{reveal(line)}</li>
                    ))}
                </ul>
                {more && <p>{more}</p>}
                <p>The button says “{reveal(payment.button)}”.</p>
            </div>
            <p>
                Neither is proof of what the site charges. Some sites charge as soon as the card is
                entered, or keep it.
            </p>
            {payment.before.length > 0 && (
                <div>
                    <p className="font-medium text-foreground">Paid there before</p>
                    <ul>
                        {payment.before.map((earlier) => (
                            <li
                                key={earlier.created_at}
                                className={earlier.status === 'began' ? 'text-warning' : undefined}
                            >
                                {shortDate(earlier.created_at)}: {reveal(earlier.amount)} for{' '}
                                {reveal(earlier.purchase)}, {howItWent(earlier)}
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </div>
    );
}
