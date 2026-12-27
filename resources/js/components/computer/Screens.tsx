import { AppWindowIcon, GlobeIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import type { ReactNode, Ref } from 'react';

import EnlargeButton from '@/components/computer/EnlargeButton';
import LiveScreen from '@/components/computer/LiveScreen';
import ScreenFrame from '@/components/computer/ScreenFrame';
import { ControlDialog } from '@/components/computer/TakeControl';
import Screenshot from '@/components/Screenshot';
import { Button } from '@/components/ui/button';
import type { ScreenKind } from '@/lib/screen';
import type { Computer, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    computer: Computer;
}

/** A computer's screen, small in its panel or over the whole window. */
export default function Screens({ nano, computer }: Props) {
    const [wanted, choose] = useWanted(computer);
    // Taking control can start a newer computer, which must not close what it was taken with...
    const [using, setUsing] = useState(false);
    const [large, setLarge] = useState(false);
    const enlarge = useRef<HTMLButtonElement>(null);
    const shared = { nano, computer, wanted, choose, using, onUse: setUsing };

    return (
        <>
            {large ? (
                // Only one of them is connected, and nothing below moves meanwhile...
                <div className="aspect-8/5 rounded-xl border bg-muted" />
            ) : (
                <CurrentScreen
                    {...shared}
                    enlarge={<EnlargeButton ref={enlarge} onClick={() => setLarge(true)} />}
                />
            )}
            <ControlDialog open={large} onChange={setLarge} closesOnEscape finalFocus={enlarge}>
                <CurrentScreen {...shared} onShrink={() => setLarge(false)} />
            </ControlDialog>
        </>
    );
}

interface CurrentScreenProps extends Omit<ScreenProps, 'children'> {
    wanted: ScreenKind;
    choose: (kind: ScreenKind) => void;
}

/**
 * The screen the nano used last, its browser or its desktop, or the one someone asks for. They're two screens
 * underneath, so that what runs on the desktop never sees what someone types in the browser.
 */
function CurrentScreen({ wanted, choose, ...props }: CurrentScreenProps) {
    const { nano, computer, using, onShrink } = props;
    const switched = useRef(false);

    if (!using && computer.used_by) {
        return (
            <Notice label={`${nano.name}’s computer`} onShrink={onShrink}>
                <p className="max-w-full wrap-anywhere">
                    {computer.used_by} is using the computer.
                </p>
                <p>You’ll see it again when they’re done.</p>
            </Notice>
        );
    }

    const hasDesktop = computer.desktop !== 'missing';
    const hasPicture = using || hasLiveBrowser(computer) || computer.screenshot;

    if (!hasDesktop && !hasPicture && !onShrink) {
        return null;
    }

    const kind = hasDesktop || using ? wanted : 'browser';
    const Shown = kind === 'desktop' ? DesktopScreen : BrowserScreen;

    return (
        <Shown {...props}>
            {hasDesktop && (
                <SwitchButton
                    ref={(button) => {
                        // It's another button on the other screen, and the focus goes along...
                        if (button && switched.current) {
                            switched.current = false;
                            button.focus();
                        }
                    }}
                    to={kind === 'desktop' ? 'browser' : 'desktop'}
                    onSwitch={(to) => {
                        switched.current = true;
                        choose(to);
                    }}
                />
            )}
        </Shown>
    );
}

interface SwitchButtonProps {
    ref: Ref<HTMLButtonElement>;
    to: ScreenKind;
    onSwitch: (to: ScreenKind) => void;
}

/** The way to the other screen. */
function SwitchButton({ ref, to, onSwitch }: SwitchButtonProps) {
    return (
        <Button ref={ref} variant="ghost" aria-label={`Show ${to}`} onClick={() => onSwitch(to)}>
            {to === 'browser' ? <GlobeIcon /> : <AppWindowIcon />}
            {to === 'browser' ? 'Browser' : 'Desktop'}
        </Button>
    );
}

function hasLiveBrowser(computer: Computer) {
    return computer.state === 'on' && computer.browser === 'ready';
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
    /** What makes it larger. */
    enlarge?: ReactNode;
    /** Makes it small again, if it fills the window. */
    onShrink?: () => void;
    /** The way to the other screen. */
    children: ReactNode;
}

/** The browser while the computer is on, and otherwise the last screenshot of it. */
function BrowserScreen(props: ScreenProps) {
    const { nano, computer, using, onUse, enlarge, onShrink, children } = props;
    const label = `${nano.name}’s browser`;

    if (using || hasLiveBrowser(computer)) {
        return (
            <LiveScreen
                nano={nano}
                screen="browser"
                on
                using={using}
                onUse={onUse}
                enlarge={enlarge}
                onShrink={onShrink}
            >
                {children}
            </LiveScreen>
        );
    }

    if (computer.screenshot) {
        return (
            <ScreenFrame
                label={label}
                about={computer.screenshot.address}
                actions={children}
                onShrink={onShrink}
            >
                <Screenshot
                    key={computer.screenshot.id}
                    nanoId={nano.id}
                    id={computer.screenshot.id}
                    className={onShrink && 'absolute inset-0 aspect-auto size-full'}
                />
                {enlarge}
            </ScreenFrame>
        );
    }

    // While it starts, or doesn't answer, the browser isn't there either...
    const isOffline =
        computer.browser === 'offline' && (computer.state === 'on' || computer.state === 'off');

    return (
        <Notice label={label} action={children} onShrink={onShrink}>
            {isOffline ? (
                <p>The browser needs internet access, which this computer doesn’t have.</p>
            ) : (
                <p>There’s nothing to see yet.</p>
            )}
        </Notice>
    );
}

function DesktopScreen(props: ScreenProps) {
    const { nano, computer, using, onUse, enlarge, onShrink, children } = props;

    if (!using && computer.desktop === 'small') {
        return (
            <Notice label={`${nano.name}’s desktop`} action={children} onShrink={onShrink}>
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
            enlarge={enlarge}
            onShrink={onShrink}
        >
            {children}
        </LiveScreen>
    );
}

interface NoticeProps extends Pick<ScreenProps, 'onShrink' | 'children'> {
    label: string;
    action?: ReactNode;
}

function Notice({ label, action, onShrink, children }: NoticeProps) {
    const text = (
        <div role="status" className="max-w-full">
            {children}
        </div>
    );

    if (onShrink) {
        return (
            <ScreenFrame label={label} actions={action} onShrink={onShrink}>
                <div className="p-4 text-center text-body-sm text-muted-foreground">{text}</div>
            </ScreenFrame>
        );
    }

    return (
        <div className="flex aspect-8/5 flex-col items-center justify-center gap-2 rounded-xl border bg-muted p-4 text-center text-body-sm text-muted-foreground">
            {text}
            {action}
        </div>
    );
}
