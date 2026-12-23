import { router } from '@inertiajs/react';
import { useState } from 'react';
import type { MouseEvent } from 'react';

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
import { MESSAGE_BOX } from '@/lib/message';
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

    function answer(event: MouseEvent, approve: boolean, always = false) {
        const byKeyboard = event.detail === 0;

        router.post(
            `/nanos/${nanoId}/approvals`,
            { message_id: messageId, calls: asked.map(({ id }) => id), approve, always },
            {
                preserveScroll: true,
                preserveState: true,
                onStart: () => setSending(true),
                onSuccess: () => {
                    // The card takes the focus with it. By touch, this would open the keyboard...
                    if (byKeyboard) {
                        document.getElementById(MESSAGE_BOX)?.focus();
                    }
                },
                onFinish: () => setSending(false),
            },
        );
    }

    return (
        <section
            aria-label="Needs your OK"
            className="max-w-[39rem] rounded-2xl bg-muted px-4 py-3"
        >
            <div>
                <p className="text-body font-medium">{question(asked)}</p>
                {reasons(asked).map((reason) => (
                    <p key={reason} className="text-body-sm break-words text-muted-foreground">
                        {reason}
                    </p>
                ))}
                {held > 0 && <p className="text-body-sm text-muted-foreground">{alsoHeld(held)}</p>}
            </div>
            <div className="mt-3 flex flex-wrap gap-2">
                <Button disabled={sending} onClick={(event) => answer(event, true)}>
                    Allow once
                </Button>
                {offer && (
                    <AlwaysAllow
                        offer={offer}
                        disabled={sending}
                        onConfirm={(event) => answer(event, true, true)}
                    />
                )}
                <Button
                    variant="secondary"
                    disabled={sending}
                    onClick={(event) => answer(event, false)}
                >
                    Deny
                </Button>
            </div>
        </section>
    );
}

interface AlwaysAllowProps {
    offer: RuleTarget;
    disabled: boolean;
    onConfirm: (event: MouseEvent) => void;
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
