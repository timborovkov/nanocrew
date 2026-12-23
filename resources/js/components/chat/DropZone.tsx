import { useState } from 'react';
import type { DragEvent, ReactNode } from 'react';

interface Props {
    label: string;
    /** What happens to files dropped here. */
    hint: string;
    /** Whether there's nowhere to put files right now. */
    closed?: boolean;
    onFiles: (files: File[]) => void;
    children: ReactNode;
}

/** An area that takes files dropped anywhere on it. */
export default function DropZone({ label, hint, closed = false, onFiles, children }: Props) {
    const [isOver, setIsOver] = useState(false);

    function over(event: DragEvent) {
        if (holdsFiles(event)) {
            // Without this the browser opens the file in place of the app, even when it isn't taken...
            event.preventDefault();
            setIsOver(true);
        }
    }

    function leave({ currentTarget, relatedTarget }: DragEvent) {
        // Going over to something inside also counts as leaving...
        if (!(relatedTarget instanceof Node && currentTarget.contains(relatedTarget))) {
            setIsOver(false);
        }
    }

    function drop(event: DragEvent) {
        if (holdsFiles(event)) {
            event.preventDefault();
            setIsOver(false);

            if (!closed) {
                onFiles(Array.from(event.dataTransfer.files));
            }
        }
    }

    return (
        <section
            aria-label={label}
            className="relative flex h-full min-w-0 flex-1 flex-col"
            onDragOver={over}
            onDragLeave={leave}
            onDrop={drop}
        >
            {children}
            {isOver && !closed && (
                <p className="pointer-events-none absolute inset-2 z-30 grid place-items-center rounded-2xl border border-dashed border-ring bg-background/90 text-body font-medium">
                    {hint}
                </p>
            )}
        </section>
    );
}

function holdsFiles({ dataTransfer }: DragEvent): boolean {
    return dataTransfer.types.includes('Files');
}
