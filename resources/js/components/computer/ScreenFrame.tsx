import { Minimize2Icon } from 'lucide-react';
import type { ReactNode } from 'react';

import { Button } from '@/components/ui/button';
import { DialogTitle } from '@/components/ui/dialog';

interface Props {
    /** Whose screen it is. */
    label: string;
    about?: ReactNode;
    /** What to do with it. */
    actions?: ReactNode;
    /** Makes it small again. With this, it fills a dialog over the whole window. */
    onShrink?: () => void;
    children: ReactNode;
}

/** A screen with a bar: a small one below it in a panel, or one on top where it fills the window. */
export default function ScreenFrame({ label, about, actions, onShrink, children }: Props) {
    if (!onShrink) {
        return (
            <figure className="overflow-hidden rounded-xl border bg-muted">
                <div className="relative">{children}</div>
                <figcaption className="flex items-center gap-2 border-t bg-card px-3 py-2 text-label text-muted-foreground">
                    <span className="min-w-0 flex-1 truncate">{about}</span>
                    {actions}
                </figcaption>
            </figure>
        );
    }

    return (
        <figure className="flex min-h-0 flex-1 flex-col">
            <figcaption className="flex items-center gap-2 border-b px-4 py-2">
                <div className="min-w-0 flex-1">
                    <DialogTitle className="truncate pr-0 text-body font-medium">
                        {label}
                    </DialogTitle>
                    <p className="truncate text-body-sm text-muted-foreground">{about}</p>
                </div>
                {actions}
                <Button variant="ghost" size="icon" aria-label="Make smaller" onClick={onShrink}>
                    <Minimize2Icon />
                </Button>
            </figcaption>
            <div className="relative flex min-h-0 flex-1 items-center justify-center bg-muted">
                {children}
            </div>
        </figure>
    );
}
