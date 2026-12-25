import type { ReactNode } from 'react';

import CopyButton from '@/components/chat/CopyButton';

/** What to send from an app so that the account there counts as theirs. */
export default function CodeToSend({ text, children }: { text: string; children: ReactNode }) {
    return (
        <div role="status" className="space-y-2 text-body">
            <p>{children}</p>
            <div className="flex items-center gap-1">
                <code className="min-w-0 flex-1 rounded-md bg-muted px-2 py-1.5 font-mono text-body-sm break-all">
                    {text}
                </code>
                <CopyButton label="Copy code" read={() => text} />
            </div>
            <p className="text-body-sm text-muted-foreground">
                It works once, for 10 minutes. Whoever sends it can write to your nanos, so don’t
                share it.
            </p>
        </div>
    );
}
