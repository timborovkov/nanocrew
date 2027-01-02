import { MessageSquarePlusIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import type { Selected } from '@/lib/selection';

interface Props {
    place: Selected['place'];
    /** Before the press can end the selection. */
    onDown: () => void;
    onPick: () => void;
}

/** Starts a comment on what's selected. It goes into something that's `relative`. */
export default function CommentSelected({ place, onDown, onPick }: Props) {
    const button = (
        <Button
            variant="ghost"
            size="sm"
            className="bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10"
            onPointerDown={onDown}
            // Or the press would end the selection before the click...
            onMouseDown={(event) => event.preventDefault()}
            onClick={onPick}
        >
            <MessageSquarePlusIcon /> Comment
        </Button>
    );

    return (
        <>
            <div
                className="absolute z-20 py-1 duration-75 animate-in fade-in-0 data-above:-translate-y-full pointer-coarse:hidden print:hidden"
                data-above={!place.isBelow || undefined}
                style={{ top: place.top, left: `min(${place.left}px, calc(100% - 8rem))` }}
            >
                {button}
            </div>
            {/* A phone has its own menu beside the words... */}
            <div className="sticky bottom-4 z-20 flex justify-center pointer-fine:hidden print:hidden">
                {button}
            </div>
        </>
    );
}
