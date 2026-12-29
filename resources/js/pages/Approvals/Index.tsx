import { Head, Link, usePage } from '@inertiajs/react';
import { SlidersHorizontalIcon } from 'lucide-react';
import { useEffect, useState } from 'react';

import ApprovalItem from '@/components/approvals/ApprovalItem';
import PageHeader from '@/components/PageHeader';
import Problem from '@/components/Problem';
import { buttonVariants } from '@/components/ui/button-variants';
import { approvalId, askedFor, countText } from '@/lib/approval-queue';
import type { Approval } from '@/lib/approval-queue';
import { jumpTo } from '@/lib/jump';
import type { Service } from '@/lib/types';
import { Answering, GoingOn } from '@/lib/use-answer';
import { NOTHING_LEFT, useApprovals } from '@/lib/use-approvals';
import { useWatching } from '@/lib/watching';

interface Props {
    /** The longest wait first. */
    approvals: Approval[];
    services: Service[];
}

/** Everything that waits for someone's OK, from all of their nanos, to go through in one place. */
export default function Index({ approvals: all, services }: Props) {
    const { approvals, problem, send, goOnFrom, list } = useApprovals(all);
    const isGone = useLinkedCard(all);

    useWatching('/approvals');

    return (
        <div className="flex h-full min-h-0 flex-col">
            <Head title="Approvals" />
            <PageHeader>
                <h1 className="text-heading3 font-medium max-md:text-heading1 max-md:font-bold">
                    Approvals
                </h1>
                <p
                    role="status"
                    className="min-w-0 flex-1 truncate text-body-sm text-muted-foreground"
                >
                    {countText(approvals)}
                </p>
                <Link
                    href="/settings/approvals"
                    aria-label="When nanos ask"
                    className={buttonVariants({ variant: 'ghost', size: 'icon' })}
                >
                    <SlidersHorizontalIcon />
                </Link>
            </PageHeader>
            <div data-scroller className="min-h-0 flex-1 overflow-y-auto">
                <div className="chat-column pt-6 pb-[calc(3rem+var(--safe-bottom))]">
                    {isGone && approvals.length > 0 && (
                        <p role="status" className="mb-6 text-body text-muted-foreground">
                            What you came for isn’t waiting any more. This still is.
                        </p>
                    )}
                    {problem && (
                        <div className="sticky top-2 z-10 mb-6 rounded-xl border bg-popover px-4 py-3">
                            <Problem text={problem} />
                        </div>
                    )}
                    <div ref={list}>
                        {approvals.length > 0 ? (
                            <Answering value={send}>
                                <GoingOn value={goOnFrom}>
                                    <ul className="space-y-12">
                                        {approvals.map((approval) => (
                                            <ApprovalItem
                                                key={approval.card.message_id}
                                                approval={approval}
                                                services={services}
                                            />
                                        ))}
                                    </ul>
                                </GoingOn>
                            </Answering>
                        ) : (
                            <Nothing />
                        )}
                    </div>
                </div>
            </div>
        </div>
    );
}

function Nothing() {
    return (
        <div
            id={NOTHING_LEFT}
            tabIndex={-1}
            className="mx-auto max-w-sm space-y-2 py-16 text-center outline-none"
        >
            <h2 className="text-heading2 font-semibold">Nothing waits for you</h2>
            <p className="text-body text-muted-foreground">
                When a nano needs your OK, you find it here, whichever chat it asks in.
            </p>
        </div>
    );
}

/** Go to the card that a link is about. Returns whether that one was gone already. */
function useLinkedCard(approvals: Approval[]): boolean {
    const { url } = usePage();
    const [linked] = useState(() => askedFor(url));
    const [isGone] = useState(
        () => linked !== undefined && !approvals.some(({ card }) => card.message_id === linked),
    );

    useEffect(() => {
        if (linked !== undefined) {
            jumpTo(approvalId(linked), false);
        }
    }, [linked]);

    return isGone;
}
