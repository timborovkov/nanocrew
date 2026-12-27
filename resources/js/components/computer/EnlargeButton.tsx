import { Maximize2Icon } from 'lucide-react';
import type { Ref } from 'react';

interface Props {
    ref?: Ref<HTMLButtonElement>;
    onClick: () => void;
}

/** Lies over a small screen, so a click anywhere on it makes it larger. */
export default function EnlargeButton({ ref, onClick }: Props) {
    return (
        <button
            ref={ref}
            type="button"
            aria-label="Enlarge"
            onClick={onClick}
            className="group absolute inset-0 cursor-zoom-in outline-none focus-visible:inset-ring-2 focus-visible:inset-ring-ring"
        >
            <span className="absolute top-2 right-2 flex size-8 items-center justify-center rounded-lg border bg-popover text-popover-foreground group-hover:bg-muted pointer-coarse:size-10">
                <Maximize2Icon className="size-4" />
            </span>
        </button>
    );
}
