import { XIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';
import type { KeyboardEvent, ReactNode } from 'react';

import BackCloses from '@/components/BackCloses';
import { Button } from '@/components/ui/button';

interface Props {
    label: string;
    onClose: () => void;
    children: ReactNode;
}

/** Opens beside a chat, or over it on a small screen. It borrows the focus while it's open. */
export default function SidePanel({ label, onClose, children }: Props) {
    const panel = useRef<HTMLElement>(null);
    const opener = useRef<Element>(null);

    useEffect(() => {
        if (!panel.current?.contains(document.activeElement)) {
            opener.current = document.activeElement;
            // It's still past the edge, and mustn't pull the page there...
            panel.current?.focus({ preventScroll: true });
        }

        return () => {
            // Someone who has moved on to something else stays there...
            if (document.activeElement === document.body && opener.current instanceof HTMLElement) {
                opener.current.focus();
            }
        };
    }, []);

    function closeOnEscape(event: KeyboardEvent<HTMLElement>) {
        // A dialog or a menu that opened from here closes by itself...
        const isInside = event.target instanceof Node && event.currentTarget.contains(event.target);

        if (event.key === 'Escape' && isInside && !event.defaultPrevented) {
            onClose();
        }
    }

    return (
        <aside
            ref={panel}
            tabIndex={-1}
            aria-label={label}
            onKeyDown={closeOnEscape}
            className="side-panel outline-none focus-visible:inset-ring-2 focus-visible:inset-ring-ring app-cover flex flex-col lg:w-96"
        >
            <BackCloses onBack={onClose} />
            <header className="app-bar flex shrink-0 items-center border-b px-4">
                <h2 className="flex-1 text-body-lg font-medium">{label}</h2>
                <Button variant="ghost" size="icon" aria-label={`Close ${label}`} onClick={onClose}>
                    <XIcon />
                </Button>
            </header>
            <div className="min-h-0 flex-1 overflow-y-auto">{children}</div>
        </aside>
    );
}
