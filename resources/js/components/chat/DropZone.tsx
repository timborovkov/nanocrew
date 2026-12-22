// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { PaperclipIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { DragEvent, ReactNode } from 'react';

interface Props {
    label: string;
    /** Leave files alone, because there's nowhere to put them. */
    closed?: boolean;
    onFiles: (files: File[]) => void;
    children: ReactNode;
}

/** The whole chat takes dropped files, and says so while they're held over it. */
export default function DropZone({ label, closed = false, onFiles, children }: Props) {
    const [over, setOver] = useState(false);
    // Moving onto something inside counts as entering that and leaving this...
    const depth = useRef(0);

    function move(event: DragEvent, by: 1 | -1) {
        if (hasFiles(event)) {
            depth.current = Math.max(0, depth.current + by);
            setOver(depth.current > 0);
        }
    }

    function drop(event: DragEvent) {
        if (hasFiles(event)) {
            // Otherwise the browser leaves the page to open the file...
            event.preventDefault();
            depth.current = 0;
            setOver(false);

            if (!closed) {
                onFiles([...event.dataTransfer.files]);
            }
        }
    }

    return (
        <section
            aria-label={label}
            className="relative flex min-w-0 flex-1 flex-col"
            onDragEnter={(event) => move(event, 1)}
            onDragLeave={(event) => move(event, -1)}
            onDragOver={(event) => {
                if (hasFiles(event)) {
                    event.preventDefault();
                }
            }}
            onDrop={drop}
        >
            {children}
            {over && !closed && (
                <div className="pointer-events-none absolute inset-2 z-30 grid place-items-center rounded-2xl border-2 border-dashed border-ring bg-background/85">
                    <p className="flex flex-col items-center gap-3 text-body-lg font-medium">
                        <PaperclipIcon className="size-6 text-muted-foreground" />
                        Drop files to add them
                    </p>
                </div>
            )}
        </section>
    );
}

function hasFiles(event: DragEvent): boolean {
    return event.dataTransfer.types.includes('Files');
}
