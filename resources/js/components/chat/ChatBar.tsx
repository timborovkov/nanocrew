import type { ReactNode } from 'react';

import PageHeader from '@/components/PageHeader';
import { cn } from '@/lib/utils';

interface Props {
    face: ReactNode;
    name: string;
    /** What they do, when there's room for it. */
    role?: string;
    /** How things stand. It's only shown when it isn't just ready, but always read out. */
    status: string;
    needsOwner: boolean;
    /** Buttons for what opens beside the chat. */
    children: ReactNode;
}

/** The bar on top of a chat. */
export default function ChatBar({ face, name, role, status, needsOwner, children }: Props) {
    const isIdle = status === 'Archived' || status === 'Waiting';

    return (
        <PageHeader plain>
            <div className="flex min-w-0 flex-1 items-center gap-2">
                {face}
                {/* In a narrow bar the status goes under the name, or the buttons leave no room for both. */}
                <div className="flex min-w-0 flex-col @xl/header:flex-row @xl/header:items-center @xl/header:gap-2">
                    <h1 className="truncate text-body font-medium">{name}</h1>
                    {role && (
                        <p className="hidden min-w-0 shrink-9999 truncate text-body-sm text-muted-foreground @xl/header:block">
                            {role}
                        </p>
                    )}
                    <p
                        role="status"
                        className={cn(
                            'truncate text-label @xl/header:max-w-60 @xl/header:shrink-0 @xl/header:text-body-sm',
                            {
                                'sr-only': status === 'Ready',
                                'text-warning': needsOwner,
                                'text-muted-foreground': isIdle,
                                'text-status-working': !needsOwner && !isIdle,
                            },
                        )}
                    >
                        {status}
                    </p>
                </div>
            </div>
            <div className="-mr-2 flex shrink-0 gap-1">{children}</div>
        </PageHeader>
    );
}
