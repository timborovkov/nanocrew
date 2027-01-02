import { ExternalLinkIcon, MessageSquarePlusIcon, XIcon } from 'lucide-react';
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';

import OfferBar from '@/components/artifacts/OfferBar';
import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { createSaves, putAsGuest } from '@/lib/artifact-data';
import type { Memory } from '@/lib/artifact-data';
import { sendOffer } from '@/lib/artifact-messages';
import type { Offer } from '@/lib/artifact-messages';
import { writeAsGuest } from '@/lib/guest-chat';
import { nameOf } from '@/lib/comments';
import type { Spot } from '@/lib/comments';
import { createFound, createReports } from '@/lib/artifact-problems';
import { FRAME, mayHaveFrozen, readFrame, SANDBOX, whileRunning } from '@/lib/frames';
import { coversChat } from '@/lib/media';
import { reveal } from '@/lib/reveal';
import { say } from '@/lib/toasts';

interface Props {
    /** What tells it from every other artifact. */
    id: string;
    source: string;
    title: string;
    memory?: Memory;
    /** Start a comment about what they selected in there. */
    onPick?: (spot: Spot) => void;
}

/** HTML that a nano made, running where it can't get to anything of ours. */
export default function HtmlFrame(props: Props) {
    const [isHeld, setIsHeld] = useState(() => mayHaveFrozen(props.id));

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

    return <Running {...props} />;
}

function Running({ id, source, title, memory, onPick }: Props) {
    const [picked, setPicked] = useState<Spot>();
    const frame = useRef<HTMLIFrameElement>(null);
    const [link, setLink] = useState<string>();
    const [problem, setProblem] = useState<string>();
    const saves = useRef<ReturnType<typeof createSaves>>(null);
    const isWaiting = useRef(false);
    const found = useRef<ReturnType<typeof createFound>>(null);
    const reports = useRef<ReturnType<typeof createReports>>(null);
    const [offer, setOffer] = useState<Offer & { nanoName: string; count: number }>();
    const isAsking = useRef(false);
    const offers = useRef(0);
    const { page = 0, revision = 0, data, canSave = false, writesTo, me } = memory ?? {};
    const { name, role } = me ?? {};
    const isGuest = role !== undefined && role !== 'member';
    // An older version may ask for what its nano has long changed...
    const canSend = canSave && writesTo !== undefined;

    const start = useEffectEvent(() => {
        const inside = frame.current?.contentWindow;
        // It would take it that nothing was saved yet, and write over what was...
        isWaiting.current = memory !== undefined && !data;

        if (!inside || isWaiting.current) {
            return;
        }

        // What it asked for before it started again still gets saved, but it's told no more of that...
        saves.current?.leave();
        const started = createSaves(
            page,
            (answer) => saves.current === started && inside.postMessage(answer, '*'),
            setProblem,
            isGuest ? { send: putAsGuest } : {},
        );
        saves.current = started;
        found.current = createFound();
        // Its origin is nobody's, so there's none to name...
        inside.postMessage({ source, data, canSave, canSend, me }, '*');
    });

    useLayoutEffect(() => whileRunning(id), [id]);

    // The frame asks as soon as it's there, so this has to listen before it can be...
    useLayoutEffect(() => {
        const hear = (event: MessageEvent<unknown>) => {
            const inside = frame.current?.contentWindow;

            if (!inside || event.source !== inside) {
                return;
            }

            const said = readFrame(event.data, window.location.origin);

            if (said?.kind === 'picked') {
                setPicked(said.spot);
            } else if (said?.kind === 'ready') {
                start();
            } else if (said?.kind === 'save' && canSave) {
                saves.current?.add(said.save);
            } else if (said?.kind === 'save') {
                inside.postMessage({ refused: said.save.id, reason: 'ReadOnly' }, '*');
            } else if (said?.kind === 'problem') {
                if (found.current?.add(said.problem)) {
                    reports.current?.add(said.problem);
                }
            } else if (said?.kind === 'offer') {
                const { id } = said.offer;

                if (!canSend) {
                    inside.postMessage({ offered: id, outcome: 'ReadOnly' }, '*');
                } else if (isAsking.current) {
                    // Another one mustn't take its place just as someone presses Send...
                    inside.postMessage({ offered: id, outcome: 'Waiting' }, '*');
                } else {
                    isAsking.current = true;
                    offers.current += 1;
                    setOffer({ ...said.offer, nanoName: writesTo, count: offers.current });
                }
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
    }, [canSave, canSend, writesTo]);

    // Someone else changed something, or this is an older version by now...
    useEffect(() => {
        if (isWaiting.current) {
            start();
        } else {
            const now = { data, canSave, canSend, me: name && role && { name, role } };
            frame.current?.contentWindow?.postMessage(now, '*');
        }
    }, [data, canSave, canSend, name, role]);

    useEffect(() => () => saves.current?.leave(), []);

    // Only of the newest version, which is the one its nano can fix. Nothing is ever
    // reported for someone from outside. One that was brought back goes on running, so what went wrong before counts too...
    useEffect(() => {
        if (!canSave || isGuest) {
            return undefined;
        }

        const started = createReports(page, revision);
        reports.current = started;
        found.current?.all().forEach(started.add);

        return () => {
            reports.current = null;
            started.leave();
        };
    }, [page, revision, canSave, isGuest]);

    /** The artifact hears only whether it went. */
    function settle({ id }: Offer, outcome: 'sent' | 'dismissed') {
        isAsking.current = false;
        setOffer(undefined);
        frame.current?.contentWindow?.postMessage({ offered: id, outcome }, '*');
    }

    async function send({
        nanoName,
        ...sent
    }: Offer & { nanoName: string }): Promise<string | undefined> {
        const problem = await (isGuest
            ? writeAsGuest(page, sent.text, true)
            : sendOffer(page, sent));

        if (!problem) {
            settle(sent, 'sent');

            if (isGuest) {
                memory?.onSent?.();
            } else if (coversChat()) {
                // Beside it, the chat shows it already...
                say({ text: `Sent to ${nanoName}` });
            }
        }

        return problem;
    }

    return (
        <div className="flex h-full min-h-0 flex-1 flex-col">
            <div className="relative flex min-h-0 flex-1 flex-col">
                <iframe
                    ref={frame}
                    data-artifact
                    data-theme="light"
                    src={FRAME}
                    sandbox={SANDBOX}
                    title={reveal(title)}
                    className="min-h-0 w-full flex-1 bg-background"
                />
                {picked && onPick && (
                    <Button
                        variant="ghost"
                        size="sm"
                        className="absolute bottom-3 left-1/2 max-w-[calc(100%-1.5rem)] -translate-x-1/2 bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10 print:hidden"
                        onClick={() => {
                            setPicked(undefined);
                            onPick(picked);
                        }}
                    >
                        <MessageSquarePlusIcon />
                        <span className="truncate">Comment on “{nameOf(picked)}”</span>
                    </Button>
                )}
            </div>
            <Problem text={problem} className="shrink-0 border-t px-5 py-2 print:hidden" />
            {/* It stays when no more can be sent, or the artifact would wait for an answer forever. */}
            {offer && (
                <OfferBar
                    key={offer.count}
                    text={offer.text}
                    nanoName={offer.nanoName}
                    onSend={() => send(offer)}
                    onDismiss={() => settle(offer, 'dismissed')}
                />
            )}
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
