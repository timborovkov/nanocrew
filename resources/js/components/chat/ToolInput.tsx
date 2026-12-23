import { useCallback, useState } from 'react';

import { Button } from '@/components/ui/button';
import { lineCount } from '@/lib/tools';
import { cn } from '@/lib/utils';

/** What a call that waits for its owner would send. Text that doesn't fit never looks complete. */
export default function ToolInput({ text }: { text: string }) {
    const [isOpen, setIsOpen] = useState(false);
    const [isCut, setIsCut] = useState(false);
    // Long lines wrap, so only the browser knows what fits...
    const measure = useCallback((box: HTMLPreElement) => {
        const observer = new ResizeObserver(() => setIsCut(box.scrollHeight > box.clientHeight));

        observer.observe(box);

        return () => observer.disconnect();
    }, []);

    return (
        <div className="overflow-hidden rounded-lg bg-chat-nano">
            <div className="relative">
                <pre
                    ref={measure}
                    className={cn(
                        'px-3 py-2 font-mono text-label leading-4.5 break-words whitespace-pre-wrap',
                        !isOpen && 'max-h-72 overflow-hidden',
                    )}
                >
                    {text}
                </pre>
                {isCut && !isOpen && (
                    <div
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-x-0 bottom-0 h-12 bg-linear-to-t from-chat-nano"
                    />
                )}
            </div>
            {(isCut || isOpen) && (
                <div className="flex items-center justify-between gap-3 border-t border-input py-1.5 pr-1.5 pl-3">
                    <span className="text-muted-foreground">
                        {isOpen ? 'This is all of it' : 'There’s more'}
                    </span>
                    <Button
                        variant="outline"
                        size="sm"
                        data-unfolds
                        onClick={() => setIsOpen(!isOpen)}
                    >
                        {isOpen
                            ? 'Show less'
                            : ['Show all', lineCount(text)].filter(Boolean).join(' ')}
                    </Button>
                </div>
            )}
        </div>
    );
}
