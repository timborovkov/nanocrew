import { Link, router } from '@inertiajs/react';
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
import { alsoHeld, offered, question, reasons } from '@/lib/approvals';
import { MESSAGE_BOX } from '@/lib/message';
import { serviceCall, toolNames } from '@/lib/tools';
import type { Nano, Offer, Question, Service } from '@/lib/types';

interface Props {
    nano: Nano;
    /** The message the calls are in, because a provider can use their IDs again later. */
    messageId: number | null;
    asked: Question[];
    /** How many other calls in the same step wait for the answer. */
    held: number;
    /** What would cover all of them from now on, if there's one such thing. */
    offer: Offer | null;
    services: Service[];
}

export default function ApprovalCard({ nano, messageId, asked, held, offer, services }: Props) {
    const uses = usesIn(asked, services);
    const lost = usesIn(
        asked.filter(({ outdated }) => outdated),
        services,
    );
    const nothingLeft = asked.every(({ outdated }) => outdated);
    const unseen = nothingLeft ? [] : uses.filter(({ review }) => review);
    const [sending, setSending] = useState(false);

    function answer(event: MouseEvent, approve: boolean, always = false) {
        const byKeyboard = event.detail === 0;

        router.post(
            `/nanos/${nano.id}/approvals`,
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
                <p className="text-body font-medium break-words">{question(asked, services)}</p>
                {reasons(asked).map((reason) => (
                    <p key={reason} className="text-body-sm break-words text-muted-foreground">
                        {reason}
                    </p>
                ))}
                {lost.length > 0 && (
                    <p className="text-body-sm break-words text-muted-foreground">
                        {toolNames(lost, uses)} changed or went away since {nano.name} asked, so it
                        won’t be used. {nothingLeft && `${nano.name} can ask again.`}
                    </p>
                )}
                {unseen.length > 0 && <Unseen unseen={unseen} uses={uses} />}
                {held > 0 && <p className="text-body-sm text-muted-foreground">{alsoHeld(held)}</p>}
            </div>
            <div className="mt-3 flex flex-wrap gap-2">
                {nothingLeft ? (
                    <Button disabled={sending} onClick={(event) => answer(event, false)}>
                        Continue without {asked.length === 1 ? 'it' : 'them'}
                    </Button>
                ) : (
                    <>
                        <Button disabled={sending} onClick={(event) => answer(event, true)}>
                            Allow once
                        </Button>
                        {offer && (
                            <AlwaysAllow
                                {...offered(offer, services)}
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
                )}
            </div>
        </section>
    );
}

type Use = ReturnType<typeof serviceCall> & object;

function usesIn(asked: Question[], services: Service[]): Use[] {
    return asked.flatMap(({ tool }) => serviceCall(tool, services) ?? []);
}

function Unseen({ unseen, uses }: { unseen: Use[]; uses: Use[] }) {
    return (
        <p className="text-body-sm break-words text-muted-foreground">
            {unseenText(unseen, uses)}
            {[...new Map(unseen.map(({ id, name }) => [id, name]))].map(([id, name]) => (
                <Link
                    key={id}
                    href={`/settings/connections/${id}`}
                    className="ml-1 underline underline-offset-4 hover:text-foreground"
                >
                    Look at {name}
                </Link>
            ))}
        </p>
    );
}

function unseenText(unseen: Use[], uses: Use[]): string {
    const [only] = unseen;

    if (new Set(unseen.map(({ call }) => call)).size > 1 || !only) {
        return `${toolNames(unseen, uses)} are new or changed since you last looked.`;
    }

    return only.review === 'new'
        ? `You haven’t looked at ${toolNames(unseen, uses)} yet.`
        : `${toolNames(unseen, uses)} changed since you last looked at it.`;
}

interface AlwaysAllowProps {
    name: string;
    scope: string;
    disabled: boolean;
    onConfirm: (event: MouseEvent) => void;
}

/** Asks again, because this covers far more than what's on the card. */
function AlwaysAllow({ name, scope, disabled, onConfirm }: AlwaysAllowProps) {
    return (
        <AlertDialog>
            <AlertDialogTrigger render={<Button variant="secondary" disabled={disabled} />}>
                Always allow
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle className="break-words">
                        Always allow: {name}
                    </AlertDialogTitle>
                    <AlertDialogDescription className="break-words">{scope}</AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction onClick={onConfirm}>Always allow</AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
