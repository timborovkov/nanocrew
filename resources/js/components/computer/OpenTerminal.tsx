import { XIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { ComponentProps } from 'react';

import CopyButton from '@/components/chat/CopyButton';
import { ControlDialog } from '@/components/computer/TakeControl';
import Terminal from '@/components/computer/Terminal';
import TerminalKeys from '@/components/computer/TerminalKeys';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { DialogDescription, DialogTitle, DialogTrigger } from '@/components/ui/dialog';
import { Spinner } from '@/components/ui/spinner';
import type { OpenTerminal as Opened } from '@/lib/terminal';
import { useTouch } from '@/lib/touch';

interface SessionProps {
    /** Where the server lets a page connect to it. */
    path: string;
    /** Whose terminal it is, such as "Ada’s terminal". */
    title: string;
    /** What someone should know before they type there. */
    about: string;
    /** What takes so long until it's there. */
    starting: string;
    onClose: () => void;
}

interface Props extends Omit<SessionProps, 'onClose'> {
    label?: string;
    variant?: ComponentProps<typeof Button>['variant'];
}

/** A button that opens a new terminal over the whole window. Closing that ends what was started in it. */
export default function OpenTerminal({
    label = 'Terminal',
    variant = 'secondary',
    ...session
}: Props) {
    const [open, setOpen] = useState(false);

    return (
        <ControlDialog
            open={open}
            onChange={setOpen}
            trigger={<DialogTrigger render={<Button variant={variant} />}>{label}</DialogTrigger>}
        >
            <TerminalSession {...session} onClose={() => setOpen(false)} />
        </ControlDialog>
    );
}

function TerminalSession({ path, title, about, starting, onClose }: SessionProps) {
    const close = useRef<HTMLButtonElement>(null);
    const touch = useTouch();
    /** Which one it is. Each has a new shell. */
    const [turn, setTurn] = useState(0);
    const [terminal, setTerminal] = useState<Opened | null>(null);
    const [away, setAway] = useState(false);
    const [ending, setEnding] = useState<string | null>(null);
    const [address, setAddress] = useState<string | null>(null);
    const [control, setControl] = useState(false);
    const [announced, setAnnounced] = useState(false);
    const status = statusOf({ ending, away, terminal });

    function restart() {
        setTurn(turn + 1);
        setTerminal(null);
        setAway(false);
        setEnding(null);
        setAddress(null);
        setControl(false);
    }

    return (
        <div className="group/terminal flex min-h-0 flex-1 flex-col">
            <header className="flex items-center gap-2 border-b px-4 py-2">
                <div className="min-w-0 flex-1">
                    <DialogTitle className="pr-0 text-body font-medium">
                        {title}: <span role="status">{status}</span>
                    </DialogTitle>
                    {/* A phone's keyboard leaves room for little else... */}
                    <DialogDescription className="text-body-sm wrap-anywhere text-muted-foreground pointer-coarse:group-has-[.xterm-helper-textarea:focus]/terminal:sr-only">
                        {about}{' '}
                        <span className="pointer-coarse:hidden">F6 leaves it by keyboard.</span>
                    </DialogDescription>
                </div>
                <Button
                    variant="outline"
                    className="sr-only focus-visible:not-sr-only focus-visible:px-2.5"
                    aria-pressed={announced}
                    onClick={() => {
                        terminal?.announce(!announced);
                        setAnnounced(!announced);
                    }}
                >
                    Screen reader support
                </Button>
                <Button ref={close} variant="secondary" onClick={onClose}>
                    Close
                </Button>
            </header>
            <div className="relative min-h-0 flex-1 bg-background">
                <Terminal
                    key={turn}
                    path={path}
                    label={title}
                    className="absolute inset-y-2 right-1 left-3"
                    onOpen={(opened) => {
                        setTerminal(opened);
                        opened.announce(announced);

                        // A finger says itself where it wants the keyboard...
                        if (!touch) {
                            opened.focus();
                        }
                    }}
                    onAway={setAway}
                    onEnd={setEnding}
                    onAddress={setAddress}
                    onLeave={() => close.current?.focus()}
                    onControlUsed={() => setControl(false)}
                />
                {/* The terminal is black until it's drawn for the first time, also on a light page... */}
                {!terminal && ending && (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-background p-4 text-center">
                        <p role="alert" className="max-w-sm wrap-anywhere">
                            {ending}
                        </p>
                        <Button variant="secondary" onClick={restart}>
                            Try again
                        </Button>
                    </div>
                )}
                {!terminal && !ending && (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-background p-4 text-center">
                        <Spinner aria-hidden />
                        <p role="status" className="max-w-sm text-muted-foreground">
                            {starting}
                        </p>
                    </div>
                )}
            </div>
            {address && <Address address={address} onClose={() => setAddress(null)} />}
            {terminal && ending && (
                <div className="flex flex-wrap items-center gap-2 border-t px-4 py-2">
                    <p role="alert" className="min-w-40 flex-1 wrap-anywhere">
                        {ending}
                    </p>
                    <Button variant="secondary" onClick={restart}>
                        New terminal
                    </Button>
                </div>
            )}
            {touch && terminal && (
                <TerminalKeys
                    terminal={terminal}
                    away={away}
                    ended={ending !== null}
                    control={control}
                    onControl={(held) => {
                        terminal.holdControl(held);
                        setControl(held);
                    }}
                />
            )}
        </div>
    );
}

function statusOf({
    ending,
    away,
    terminal,
}: {
    ending: string | null;
    away: boolean;
    terminal: Opened | null;
}): string {
    if (ending) {
        return 'Closed';
    }

    if (away) {
        return 'Connection lost. Reconnecting…';
    }

    return terminal ? 'Connected' : 'Connecting…';
}

/** Where a link in the terminal goes, before anyone opens it. A program can call it anything. */
function Address({ address, onClose }: { address: string; onClose: () => void }) {
    return (
        <div className="flex flex-wrap items-center justify-end gap-2 border-t px-4 py-2">
            <code
                role="status"
                className="max-h-24 min-w-64 flex-1 overflow-y-auto font-mono text-label break-all"
            >
                {address}
            </code>
            <CopyButton label="Copy address" read={() => address} />
            <a
                href={address}
                target="_blank"
                rel="noopener noreferrer"
                className={buttonVariants({ variant: 'secondary' })}
            >
                Open link
            </a>
            <Button variant="ghost" size="icon" aria-label="Hide address" onClick={onClose}>
                <XIcon />
            </Button>
        </div>
    );
}
