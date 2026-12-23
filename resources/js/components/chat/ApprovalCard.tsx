import { router } from '@inertiajs/react';
import { useState } from 'react';
import type { MouseEvent } from 'react';

import ChatCard from '@/components/chat/ChatCard';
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
import { cardId } from '@/lib/jump';
import { MESSAGE_BOX } from '@/lib/message';
import type { Card, RuleTarget } from '@/lib/types';

interface Props {
    nanoId: number;
    card: Card;
    /** How many other calls in the same step wait for the answer. */
    held: number;
}

export default function ApprovalCard({ nanoId, card, held }: Props) {
    const { message_id: messageId, questions: asked, offer } = card;
    const [sending, setSending] = useState(false);

    function answer(event: MouseEvent, approve: boolean, always = false) {
        const byKeyboard = event.detail === 0;

        router.post(
            `/nanos/${nanoId}/approvals`,
            // A provider can use the calls' IDs again later, so say which message they're in...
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
        <ChatCard
            id={cardId(messageId)}
            label="Needs your OK"
            title={question(asked)}
            actions={
                <>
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
                </>
            }
        >
            {reasons(asked).map((reason) => (
                <p key={reason}>{reason}</p>
            ))}
            {held > 0 && <p>{alsoHeld(held)}</p>}
        </ChatCard>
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
