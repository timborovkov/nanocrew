import { router } from '@inertiajs/react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';

interface Props {
    nanoId: number;
    /** The message the calls are in, because a provider can use their IDs again later. */
    messageId: number | null;
    calls: string[];
}

export default function ApprovalCard({ nanoId, messageId, calls }: Props) {
    const [sending, setSending] = useState(false);

    function answer(approve: boolean) {
        router.post(
            `/nanos/${nanoId}/approvals`,
            { message_id: messageId, calls, approve },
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
            <p className="flex-1 text-body font-medium">
                {calls.length === 1 ? 'Run this command?' : `Run these ${calls.length} commands?`}
            </p>
            <Button variant="secondary" disabled={sending} onClick={() => answer(false)}>
                Don’t run
            </Button>
            <Button disabled={sending} onClick={() => answer(true)}>
                Run
            </Button>
        </section>
    );
}
