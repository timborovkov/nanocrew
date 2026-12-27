import type { ReactNode } from 'react';

import ScreenFrame from '@/components/computer/ScreenFrame';
import TakeControl from '@/components/computer/TakeControl';
import WatchedScreen from '@/components/computer/WatchedScreen';
import { DESKTOP_CLOSED, useEnding, usePageVisible } from '@/lib/screen';
import type { Ending, ScreenKind } from '@/lib/screen';
import type { Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    screen: ScreenKind;
    /** Whether the computer is on. */
    on: boolean;
    /** Whether its owner has control. */
    using: boolean;
    onUse: (using: boolean) => void;
    /** More to do with it, beside its button. */
    children?: ReactNode;
    /** What makes it larger. */
    enlarge?: ReactNode;
    /** Makes it small again, if it fills the window. */
    onShrink?: () => void;
}

function aboutScreen(nano: Nano, screen: ScreenKind, ending: Ending | null) {
    if (nano.archived_at) {
        return 'You can only look.';
    }

    if (ending?.closed) {
        return 'For files, documents and a terminal.';
    }

    return screen === 'desktop' ? 'Live desktop' : 'Live browser';
}

/** What a nano's browser or desktop shows, with a button to use it. */
export default function LiveScreen({
    nano,
    screen,
    on,
    using,
    onUse,
    children,
    enlarge,
    onShrink,
}: Props) {
    const visible = usePageVisible();
    const connection = useEnding(visible && on && !using);
    const ending = on || using ? connection.ending : DESKTOP_CLOSED;

    function changeControl(next: boolean) {
        onUse(next);
        connection.retry();
    }

    return (
        <ScreenFrame
            label={`${nano.name}’s ${screen}`}
            about={aboutScreen(nano, screen, ending)}
            onShrink={onShrink}
            actions={
                <>
                    {children}
                    {!nano.archived_at && (
                        <TakeControl
                            nano={nano}
                            screen={screen}
                            label={ending?.closed ? 'Open desktop' : undefined}
                            variant={onShrink ? 'default' : 'secondary'}
                            onChange={changeControl}
                        />
                    )}
                </>
            }
        >
            <WatchedScreen
                // Whoever had control sees it connect again...
                key={String(using)}
                label={screen === 'desktop' ? `${nano.name}’s desktop` : `${nano.name}’s screen`}
                nanoId={nano.id}
                screen={screen}
                connection={connection}
                ending={ending}
                wanted={visible && !using}
                className={onShrink && 'aspect-auto size-full'}
            >
                {enlarge}
            </WatchedScreen>
        </ScreenFrame>
    );
}
