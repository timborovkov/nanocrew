import { PanelLeftIcon } from 'lucide-react';
import { flushSync } from 'react-dom';

import { Button } from '@/components/ui/button';
import { sidebar, useSidebarFolded } from '@/lib/folding';
import { cn } from '@/lib/utils';

const HIDE = 'hide-sidebar';
const SHOW = 'show-sidebar';

/** Fold the sidebar or bring it back. The button for that is somewhere else then, and takes the focus. */
function fold(folds: boolean): void {
    flushSync(() => sidebar.fold(folds));
    document.getElementById(folds ? SHOW : HIDE)?.focus();
}

export function HideSidebar() {
    return (
        <Button
            id={HIDE}
            variant="ghost"
            size="icon"
            aria-label="Hide sidebar"
            className="text-muted-foreground max-md:hidden"
            onClick={() => fold(true)}
        >
            <PanelLeftIcon />
        </Button>
    );
}

/** At the start of a page's bar, while the sidebar is folded. */
export function ShowSidebar({ className }: { className?: string }) {
    return (
        useSidebarFolded() && (
            <Button
                id={SHOW}
                variant="ghost"
                size="icon"
                aria-label="Show sidebar"
                className={cn('text-muted-foreground max-md:hidden', className)}
                onClick={() => fold(false)}
            >
                <PanelLeftIcon />
            </Button>
        )
    );
}
