import { router } from '@inertiajs/react';
import { useState } from 'react';

import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';
import { alsoHeld, question, reasons, ruleName, ruleScope } from '@/lib/approvals';
import type { Question, RuleTarget } from '@/lib/types';

interface Props {
    nanoId: number;
    /** The message the calls are in, because a provider can use their IDs again later. */
    messageId: number | null;
    asked: Question[];
    /** How many other calls in the same step wait for the answer. */
    held: number;
    /** The rule that would cover all of them, if there is one. */
    offer: RuleTarget | null;
}

export default function ApprovalCard({ nanoId, messageId, asked, held, offer }: Props) {
    const [sending, setSending] = useState(false);

    function answer(approve: boolean, always = false) {
        router.post(
            `/nanos/${nanoId}/approvals`,
            { message_id: messageId, calls: asked.map(({ id }) => id), approve, always },
            {
                preserveScroll: true,
                preserveState: true,
                onStart: () => setSending(true),
                onFinish: () => setSending(false),
            },
        );
    }

    return (
        <section
            aria-label="Needs your OK"
            className="flex max-w-[39rem] flex-wrap items-center gap-3 rounded-2xl bg-muted px-4 py-3"
        >
            <div className="min-w-48 flex-1">
                <p className="text-body font-medium">{question(asked)}</p>
                {reasons(asked).map((reason) => (
                    <p key={reason} className="text-body-sm break-words text-muted-foreground">
                        {reason}
                    </p>
                ))}
                {held > 0 && <p className="text-body-sm text-muted-foreground">{alsoHeld(held)}</p>}
            </div>
            <div className="flex flex-wrap gap-2">
                <Button variant="secondary" disabled={sending} onClick={() => answer(false)}>
                    Deny
                </Button>
                {offer && (
                    <AlwaysAllow
                        offer={offer}
                        disabled={sending}
                        onConfirm={() => answer(true, true)}
                    />
                )}
                <Button disabled={sending} onClick={() => answer(true)}>
                    Allow once
                </Button>
            </div>
        </section>
    );
}

interface AlwaysAllowProps {
    offer: RuleTarget;
    disabled: boolean;
    onConfirm: () => void;
}

/** Asks again, because this covers far more than what's on the card. */
function AlwaysAllow({ offer, disabled, onConfirm }: AlwaysAllowProps) {
    return (
        <AlertDialog>
            <AlertDialogTrigger render={<Button variant="secondary" disabled={disabled} />}>
                Always allow
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle className="break-words">
                        Always allow: {ruleName(offer)}
                    </AlertDialogTitle>
                    <AlertDialogDescription>
                        {ruleScope({ ...offer, effect: 'allow' })} You can undo this in Settings,
                        under Approvals.
                    </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction onClick={onConfirm}>Always allow</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
