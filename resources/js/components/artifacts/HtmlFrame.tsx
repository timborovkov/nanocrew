import { ExternalLinkIcon, XIcon } from 'lucide-react';
import { useLayoutEffect, useRef, useState } from 'react';

import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { FRAME, mayHaveFrozen, readFrame, SANDBOX, whileRunning } from '@/lib/frames';
import { reveal } from '@/lib/reveal';

interface Props {
    /** What tells it from every other artifact. */
    id: string;
    source: string;
    title: string;
}

/** HTML that a nano made, running where it can't get to anything of ours. */
export default function HtmlFrame({ id, source, title }: Props) {
    const [isHeld, setIsHeld] = useState(() => mayHaveFrozen(id));

    if (isHeld) {
        return (
            <div className="m-auto flex flex-col items-center gap-4 px-5 py-10 text-center text-body text-muted-foreground">
                <p className="max-w-prose">
                    This tab closed or stopped answering while this was open. If it happens again,
                    ask for a change.
                </p>
                <Button variant="secondary" onClick={() => setIsHeld(false)}>
                    Show it
                </Button>
            </div>
        );
    }

    return <Running id={id} source={source} title={title} />;
}

function Running({ id, source, title }: Props) {
    const frame = useRef<HTMLIFrameElement>(null);
    const [link, setLink] = useState<string>();

    useLayoutEffect(() => whileRunning(id), [id]);

    // The frame asks as soon as it's there, so this has to listen before it can be...
    useLayoutEffect(() => {
        const hear = (event: MessageEvent<unknown>) => {
            const inside = frame.current?.contentWindow;

            if (!inside || event.source !== inside) {
                return;
            }

            const said = readFrame(event.data, window.location.origin);

            if (said?.kind === 'ready') {
                // Its origin is nobody's, so there's none to name...
                inside.postMessage({ source }, '*');
            } else if (said) {
                // Another one mustn't take its place just as someone presses the button...
                setLink((shown) => shown ?? said.address);
            }
        };

        // What moves in there holds still meanwhile, or their letters would have to wait for it...
        const typing = () => frame.current?.contentWindow?.postMessage({ typing: true }, '*');

        window.addEventListener('message', hear);
        document.addEventListener('keydown', typing, true);
        document.addEventListener('input', typing, true);

        return () => {
            window.removeEventListener('message', hear);
            document.removeEventListener('keydown', typing, true);
            document.removeEventListener('input', typing, true);
        };
    }, [source]);

    return (
        <div className="flex h-full min-h-0 flex-1 flex-col">
            <iframe
                ref={frame}
                data-artifact
                data-theme="light"
                src={FRAME}
                sandbox={SANDBOX}
                title={reveal(title)}
                className="min-h-0 w-full flex-1 bg-background"
            />
            {link && (
                <div
                    role="status"
                    className="flex shrink-0 items-center gap-2 border-t bg-card px-5 py-2 text-body print:hidden"
                >
                    <p className="line-clamp-3 min-w-0 flex-1 wrap-anywhere">{reveal(link)}</p>
                    <a
                        href={link}
                        target="_blank"
                        rel="noopener noreferrer"
                        className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                        onClick={() => setLink(undefined)}
                    >
                        <ExternalLinkIcon /> Open link
                    </a>
                    <Button
                        variant="ghost"
                        size="icon"
                        aria-label="Don’t open the link"
                        onClick={() => setLink(undefined)}
                    >
                        <XIcon />
                    </Button>
                </div>
            )}
        </div>
    );
}
