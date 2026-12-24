import { useState } from 'react';
import type { ReactNode } from 'react';

import LiveScreen from '@/components/computer/LiveScreen';
import Screenshot from '@/components/Screenshot';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import type { ScreenKind } from '@/lib/screen';
import type { Computer, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    computer: Computer;
}

/** What a computer's browser shows and, if it has one, its desktop. */
export default function Screens({ nano, computer }: Props) {
    const [shown, setShown] = useState<ScreenKind>('browser');
    // Taking control can start a newer computer, which must not close what it was taken with...
    const [using, setUsing] = useState(false);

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

    // Without a choice, nothing is a tab. It has to stay in this place even so, or whoever takes control
    // would lose what they do that with...
    const alone = hasDesktop ? {} : { role: 'presentation', tabIndex: -1 };

    return (
        <Tabs value={hasDesktop || using ? shown : 'browser'} onValueChange={setShown}>
            {hasDesktop && (
                <TabsList className="w-full">
                    <TabsTrigger value="browser">Browser</TabsTrigger>
                    <TabsTrigger value="desktop">Desktop</TabsTrigger>
                </TabsList>
            )}
            <TabsContent value="browser" {...alone}>
                <BrowserScreen nano={nano} computer={computer} using={using} onUse={setUsing} />
            </TabsContent>
            <TabsContent value="desktop">
                <DesktopScreen nano={nano} computer={computer} using={using} onUse={setUsing} />
            </TabsContent>
        </Tabs>
    );
}

interface ScreenProps extends Props {
    using: boolean;
    onUse: (using: boolean) => void;
}

/** The browser while the computer is on, and otherwise the last screenshot of it. */
function BrowserScreen({ nano, computer, using, onUse }: ScreenProps) {
    if (using || (computer.state === 'on' && computer.browser === 'ready')) {
        return <LiveScreen nano={nano} screen="browser" on using={using} onUse={onUse} />;
    }

    if (computer.screenshot) {
        return (
            <figure className="overflow-hidden rounded-xl border bg-muted">
                <Screenshot
                    key={computer.screenshot.id}
                    nanoId={nano.id}
                    id={computer.screenshot.id}
                />
                <figcaption className="truncate border-t bg-card px-3 py-2 text-label text-muted-foreground">
                    {computer.screenshot.address}
                </figcaption>
            </figure>
        );
    }

    // While it starts, or doesn't answer, the browser isn't there either...
    const isOffline =
        computer.browser === 'offline' && (computer.state === 'on' || computer.state === 'off');

    return (
        <Notice>
            {isOffline ? (
                <p>The browser needs internet access, which this computer doesn’t have.</p>
            ) : (
                <p>There’s nothing to see yet.</p>
            )}
        </Notice>
    );
}

function DesktopScreen({ nano, computer, using, onUse }: ScreenProps) {
    if (!using && computer.desktop === 'small') {
        return (
            <Notice>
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
        />
    );
}

function Notice({ children }: { children: ReactNode }) {
    return (
        <div
            role="status"
            className="flex aspect-8/5 flex-col items-center justify-center rounded-xl border bg-muted p-4 text-center text-body-sm text-muted-foreground"
        >
            {children}
        </div>
    );
}
