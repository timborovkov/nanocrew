import type { ReactNode, Ref } from 'react';

import { cn } from '@/lib/utils';

interface Props {
    /** Of its title, which names the whole of it. */
    id: string;
    title: ReactNode;
    /** What it's for, if the title doesn't say enough. */
    about?: ReactNode;
    /** Something small beside the title, that's about all of it. */
    action?: ReactNode;
    children?: ReactNode;
    className?: string;
    /** For one that takes the focus when what had it goes away. */
    titleRef?: Ref<HTMLHeadingElement>;
}

/** One thing to set: what it is on the left, and what to do on the right. Without the room, one above the other. */
export default function Setting(props: Props) {
    const { id, title, about, action, children, className, titleRef } = props;

    return (
        <section
            aria-labelledby={id}
            className="grid grid-cols-1 gap-x-12 gap-y-4 border-t py-8 @3xl/settings:grid-cols-[17rem_minmax(0,1fr)]"
        >
            <div className="min-w-0">
                <h2
                    ref={titleRef}
                    id={id}
                    tabIndex={titleRef ? -1 : undefined}
                    className="text-body-lg font-medium outline-none wrap-anywhere"
                >
                    {title}
                </h2>
                {about && (
                    <div className="mt-1 space-y-2 text-body-sm wrap-anywhere text-muted-foreground">
                        {about}
                    </div>
                )}
                {action && <div className="mt-3">{action}</div>}
            </div>
            <div className={cn('min-w-0', className)}>{children}</div>
        </section>
    );
}
