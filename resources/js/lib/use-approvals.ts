import { router } from '@inertiajs/react';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';

import { approvalId, hasMoved, isTooSoon, nameOfCard, nextTo } from '@/lib/approval-queue';
import type { Approval } from '@/lib/approval-queue';
import { inBackground, inTurn, NOT_SAVED } from '@/lib/saves';
import type { Answer } from '@/lib/use-answer';

/** What an answer changes on this page. */
const PROPS = ['approvals', 'toApprove', 'crew', 'groups'];

/** For how long a list that was read before an answer may still come. */
const LATE = 3000;

/** Takes answers as quickly as someone gives them. A card goes at once, and comes back if that failed. */
export function useApprovals(all: Approval[]) {
    const [sent, setSent] = useState<ReadonlySet<number>>(new Set());
    const [problem, setProblem] = useState<string>();
    const approvals = all.filter(({ card }) => !sent.has(card.message_id));

    function show(messageId: number) {
        setSent((before) => new Set([...before].filter((id) => id !== messageId)));
    }

    function send(nanoId: number, answer: Answer, byKeyboard: boolean) {
        const messageId = answer.message_id;
        const approval = approvals.find(({ card }) => card.message_id === messageId);
        const next = nextTo(approvals, messageId);
        const fail = (reason: string) => {
            show(messageId);
            setProblem(approval ? `${nameOfCard(approval)}: ${reason}` : reason);
        };

        setProblem(undefined);
        setSent((before) => new Set([...before, messageId]));

        if (byKeyboard) {
            goOnAt(next);
        }

        // One after the other, or each would cancel the one before...
        inTurn((done) =>
            router.post(`/nanos/${nanoId}/approvals`, answer, {
                ...inBackground,
                only: PROPS,
                onSuccess: () => {
                    setTimeout(() => show(messageId), LATE);
                },
                onError: (errors) => fail(Object.values(errors)[0] ?? NOT_SAVED),
                onNetworkError: () => {
                    fail(NOT_SAVED);

                    return false;
                },
                onHttpException: ({ status }) => {
                    if (status === 409) {
                        // It was answered elsewhere, or ended...
                        setProblem(
                            'That one wasn’t waiting any more, so your answer didn’t count.',
                        );
                        router.reload({ only: PROPS, onFinish: () => show(messageId) });
                    } else {
                        fail(NOT_SAVED);
                    }

                    return false;
                },
                onFinish: done,
            }),
        );
    }

    function goOnFrom(messageId: number) {
        const next = nextTo(approvals, messageId);

        return () => goOnAt(next);
    }

    return { approvals, problem, send, goOnFrom, list: useSteadyClicks(approvals) };
}

/** Stops a click on a card that slid under the pointer a moment ago. Returns a ref for what holds the cards. */
function useSteadyClicks(approvals: Approval[]): RefObject<HTMLDivElement | null> {
    const list = useRef<HTMLDivElement>(null);
    const ids = approvals.map(({ card }) => card.message_id).join(',');
    const shown = useRef(ids);
    const movedAt = useRef(-Infinity);

    useLayoutEffect(() => {
        const read = (list: string) => list.split(',').filter(Boolean).map(Number);

        if (hasMoved(read(shown.current), read(ids))) {
            movedAt.current = performance.now();
        }

        shown.current = ids;
    }, [ids]);

    // On its way down, so no button gets it...
    useEffect(() => {
        const element = list.current;
        const stop = (event: MouseEvent) => {
            if (isTooSoon(event, movedAt.current)) {
                event.preventDefault();
                event.stopPropagation();
            }
        };

        element?.addEventListener('click', stop, { capture: true });

        return () => element?.removeEventListener('click', stop, { capture: true });
    }, []);

    return list;
}

/** The card took the focus with it. The next one gets it whole, so nobody says yes to it by accident. */
function goOnAt(messageId: number | undefined): void {
    setTimeout(() => {
        const next = messageId && document.getElementById(approvalId(messageId));

        (next || document.getElementById(NOTHING_LEFT))?.focus();
    });
}

/** What takes the place of the list once it's empty. */
export const NOTHING_LEFT = 'nothing-left';
