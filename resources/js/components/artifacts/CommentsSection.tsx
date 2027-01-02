import { XIcon } from 'lucide-react';
import type { KeyboardEvent, ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface Props {
    /** What's beside the heading. */
    more?: ReactNode;
    className?: string;
    onClose: () => void;
    children: ReactNode;
}

/** The comments on something, below it, so both are in sight. */
export default function CommentsSection({ more, className, onClose, children }: Props) {
    function closeOnEscape(event: KeyboardEvent) {
        // Only this, and not what it's about too...
        if (event.key === 'Escape' && !event.defaultPrevented) {
            event.preventDefault();
            onClose();
        }
    }

    return (
        <section
            aria-label="Comments"
            onKeyDown={closeOnEscape}
            className={cn(
                'flex max-h-[50%] shrink-0 flex-col border-t bg-card print:hidden',
                className,
            )}
        >
            <header className="flex shrink-0 items-center gap-1 py-1.5 pr-3 pl-5">
                <h3 className="min-w-0 flex-1 text-body font-medium">Comments</h3>
                {more}
                <Button variant="ghost" size="icon" aria-label="Close comments" onClick={onClose}>
                    <XIcon />
                </Button>
            </header>
            {children}
        </section>
    );
}
