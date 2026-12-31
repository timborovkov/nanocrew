import { XIcon } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { reveal } from '@/lib/reveal';

/** The artifact decides when this shows, so a press that was meant for the artifact mustn't send it. */
const SETTLES = 700;

interface Props {
    /** What the artifact wrote, which is just what would be sent. */
    text: string;
    nanoName: string;
    /** Returns why it didn't go, if it didn't. */
    onSend: () => Promise<string | undefined>;
    onDismiss: () => void;
}

/** Asks whether a message that an HTML artifact has put together may go to its nano, and shows all of it. */
export default function OfferBar({ text, nanoName, onSend, onDismiss }: Props) {
    const [isSettled, setIsSettled] = useState(false);
    const [isSending, setIsSending] = useState(false);
    const [isCut, setIsCut] = useState(false);
    const [problem, setProblem] = useState<string>();

    // Only the browser knows what fits...
    const measure = useCallback((box: HTMLElement) => {
        const observer = new ResizeObserver(() => setIsCut(box.scrollHeight > box.clientHeight));

        observer.observe(box);

        return () => observer.disconnect();
    }, []);

    useEffect(() => {
        const timer = setTimeout(() => setIsSettled(true), SETTLES);

        return () => clearTimeout(timer);
    }, []);

    function send() {
        setIsSending(true);
        void onSend()
            .then(setProblem)
            .finally(() => setIsSending(false));
    }

    return (
        <div className="shrink-0 border-t bg-card px-5 py-2 text-body print:hidden">
            <div className="flex items-center gap-1">
                <p role="status" className="min-w-0 flex-1 pr-1 wrap-anywhere">
                    Send this to {nanoName}? The artifact wrote it.
                </p>
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={!isSettled || isSending}
                    onClick={send}
                >
                    {isSending && <Spinner />} Send
                </Button>
                <Button
                    variant="ghost"
                    size="icon"
                    aria-label="Don’t send"
                    disabled={isSending}
                    onClick={onDismiss}
                >
                    <XIcon />
                </Button>
            </div>
            <section
                ref={measure}
                aria-label="The message"
                // With the keyboard, that's how to get to the rest of a long one...
                tabIndex={isCut ? 0 : undefined}
                data-scroller
                className="mt-1 max-h-40 overflow-y-auto rounded-md outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
                <p
                    dir="auto"
                    className="text-body-sm wrap-anywhere whitespace-pre-wrap text-muted-foreground"
                >
                    {reveal(text)}
                </p>
            </section>
            {isCut && (
                <p className="pt-1 text-label">It’s longer than this. Scroll to read the rest.</p>
            )}
            <Problem text={problem} className="pt-1" />
        </div>
    );
}
