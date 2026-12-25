import { AppWindowIcon, GlobeIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { ReactNode } from 'react';

import LiveScreen from '@/components/computer/LiveScreen';
import Screenshot from '@/components/Screenshot';
import { Button } from '@/components/ui/button';
import type { ScreenKind } from '@/lib/screen';
import type { Computer, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    computer: Computer;
}

/**
 * A computer's screen: the one the nano used last, its browser or its desktop, or the one someone asks for. They're two screens
 * underneath, so that what runs on the desktop never sees what someone types in the browser.
 */
export default function Screens({ nano, computer }: Props) {
    const [wanted, choose] = useWanted(computer);
    // Taking control can start a newer computer, which must not close what it was taken with...
    const [using, setUsing] = useState(false);
    const switched = useRef(false);

    if (!using && computer.used_by) {
        return (
            <Notice>
                <p className="max-w-full wrap-anywhere">
                    {computer.used_by} is using the computer.
                </p>
                <p>You’ll see it again when they’re done.</p>
            </Notice>
        );
    }

    const hasDesktop = computer.desktop !== 'missing';
    const isLive = using || (computer.state === 'on' && computer.browser === 'ready');

    if (!hasDesktop && !isLive && !computer.screenshot) {
        return null;
    }

    const kind = hasDesktop || using ? wanted : 'browser';
    const Shown = kind === 'desktop' ? DesktopScreen : BrowserScreen;

    return (
        <Shown nano={nano} computer={computer} using={using} onUse={setUsing}>
            {hasDesktop && (
                <Button
                    ref={(button) => {
                        // It's another button on the other screen, and the focus goes along...
                        if (button && switched.current) {
                            switched.current = false;
                            button.focus();
                        }
                    }}
                    variant="ghost"
                    aria-label={kind === 'desktop' ? 'Show browser' : 'Show desktop'}
                    onClick={() => {
                        switched.current = true;
                        choose(kind === 'desktop' ? 'browser' : 'desktop');
                    }}
                >
                    {kind === 'desktop' ? <GlobeIcon /> : <AppWindowIcon />}
                    {kind === 'desktop' ? 'Browser' : 'Desktop'}
                </Button>
            )}
        </Shown>
    );
}

/** The screen the nano used last, unless someone chose one. That counts until the nano goes on with the other. */
function useWanted(computer: Computer): [ScreenKind, (kind: ScreenKind) => void] {
    const [chosen, setChosen] = useState<{ kind: ScreenKind; over: ScreenKind }>();
    const lastUsed = computer.state === 'on' ? computer.last_used : 'browser';

    return [
        chosen?.over === lastUsed ? chosen.kind : lastUsed,
        (kind) => setChosen({ kind, over: lastUsed }),
    ];
}

interface ScreenProps extends Props {
    using: boolean;
    onUse: (using: boolean) => void;
    /** The way to the other screen. */
    children: ReactNode;
}

/** The browser while the computer is on, and otherwise the last screenshot of it. */
function BrowserScreen({ nano, computer, using, onUse, children }: ScreenProps) {
    if (using || (computer.state === 'on' && computer.browser === 'ready')) {
        return (
            <LiveScreen nano={nano} screen="browser" on using={using} onUse={onUse}>
                {children}
            </LiveScreen>
        );
    }

    if (computer.screenshot) {
        return (
            <figure className="overflow-hidden rounded-xl border bg-muted">
                <Screenshot
                    key={computer.screenshot.id}
                    nanoId={nano.id}
                    id={computer.screenshot.id}
                />
                <figcaption className="flex items-center gap-2 border-t bg-card px-3 py-2 text-label text-muted-foreground">
                    <span className="min-w-0 flex-1 truncate">{computer.screenshot.address}</span>
                    {children}
                </figcaption>
            </figure>
        );
    }

    // While it starts, or doesn't answer, the browser isn't there either...
    const isOffline =
        computer.browser === 'offline' && (computer.state === 'on' || computer.state === 'off');

    return (
        <Notice action={children}>
            {isOffline ? (
                <p>The browser needs internet access, which this computer doesn’t have.</p>
            ) : (
                <p>There’s nothing to see yet.</p>
            )}
        </Notice>
    );
}

function DesktopScreen({ nano, computer, using, onUse, children }: ScreenProps) {
    if (!using && computer.desktop === 'small') {
        return (
            <Notice action={children}>
                <p>The desktop needs a computer with at least 1.5 GB of memory.</p>
                <p>Whoever runs this install can set that with SANDBOX_MEMORY.</p>
            </Notice>
        );
    }

    return (
        <LiveScreen
            nano={nano}
            screen="desktop"
            // Nobody answered just now, which ends nothing for whoever is watching...
            on={computer.state === 'on' || computer.state === 'unavailable'}
            using={using}
            onUse={onUse}
        >
            {children}
        </LiveScreen>
    );
}

function Notice({ action, children }: { action?: ReactNode; children: ReactNode }) {
    return (
        <div className="flex aspect-8/5 flex-col items-center justify-center gap-2 rounded-xl border bg-muted p-4 text-center text-body-sm text-muted-foreground">
            <div role="status" className="max-w-full">
                {children}
            </div>
            {action}
        </div>
    );
}
