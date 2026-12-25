import type { ReactNode } from 'react';

interface Props {
    title: string;
    /** Something there needs them, so they shouldn't have to look for it. */
    open: boolean;
    children: ReactNode;
}

/** How an app is set up for everyone. Only whoever installed Nanocrew sees it, and seldom needs it. */
export default function Setup({ title, open, children }: Props) {
    return (
        <details open={open} className="rounded-lg border border-border">
            <summary className="cursor-pointer rounded-lg px-4 py-3 text-body font-medium outline-none hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring">
                {title}
            </summary>
            <div className="px-4 pt-1 pb-4">{children}</div>
        </details>
    );
}
