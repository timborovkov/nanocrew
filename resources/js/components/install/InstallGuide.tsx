import type { ReactNode } from 'react';

import CopyLine from '@/components/CopyLine';
import QrCode from '@/components/install/QrCode';
import Steps from '@/components/install/Steps';
import { Button } from '@/components/ui/button';
import {
    install,
    SERVER_GUIDE,
    isOnlyHere,
    isPhone,
    mayHavePasskeys,
    useInstall,
} from '@/lib/install';
import type { OwnApp, Way } from '@/lib/install';

/** What there is to say where there are no steps. */
function wordsFor(way: Way, app?: OwnApp): string | undefined {
    switch (way) {
        // For an artifact, that's Nanocrew's window. In its own, nobody is asked...
        case 'installed':
            return app ? undefined : 'You’re using the installed app.';
        case 'added':
            return `${app?.name ?? 'Nanocrew'} is installed. Open it from your apps.`;
        case 'none':
            return 'This browser can’t install it. Chrome and Edge can, and so can Safari on macOS Sonoma or newer.';
        default:
            return undefined;
    }
}

interface Props {
    /** Whether people came for nothing else. */
    isMain?: boolean;
    /** The artifact it's about, if it isn't Nanocrew. */
    app?: OwnApp;
}

/** The one place that says how to install Nanocrew, or an artifact as an app of its own. */
export default function InstallGuide({ isMain = false, app }: Props) {
    const here = <ThisDevice isMain={isMain} app={app} />;

    if (isPhone(navigator.userAgent, navigator.maxTouchPoints)) {
        return here;
    }

    return (
        <div className="space-y-6">
            <Part title="On your phone">
                <OnPhone app={app} />
            </Part>
            <Part title="On this computer">{here}</Part>
        </div>
    );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="space-y-3">
            <h3 className="text-body font-medium">{title}</h3>
            {children}
        </section>
    );
}

function ThisDevice({ isMain, app }: { isMain: boolean; app?: OwnApp }) {
    const way = useInstall();
    const words = wordsFor(way, app);

    if (words) {
        return <p className="text-body text-muted-foreground">{words}</p>;
    }

    if (way === 'button') {
        return (
            <Button variant={isMain ? 'default' : 'secondary'} onClick={install}>
                Install
            </Button>
        );
    }

    if (way === 'insecure') {
        return <Insecure app={app} />;
    }

    if (app && way === 'installed') {
        return <InAnotherApp app={app} />;
    }

    if (way === 'iphone-in-app' || way === 'iphone-elsewhere' || way === 'android-in-app') {
        const isAndroid = way === 'android-in-app';

        return (
            <div className="space-y-3">
                <p className="text-body">
                    Open this in {isAndroid ? 'Chrome' : 'Safari'}. It can’t be installed from here.
                </p>
                <Address app={app} />
            </div>
        );
    }

    return <ByHand way={way} app={app} />;
}

function ByHand({ way, app }: { way: Way; app?: OwnApp }) {
    const isApple = way === 'mac' || way.startsWith('iphone');

    return (
        <div className="space-y-4">
            {isApple && (app ? <MayAsk isGuest={app.isGuest} /> : <LoginAgain />)}
            <Steps way={way} app={app?.name} />
            {app && !app.isGuest && !isApple && <Beside />}
            {!app && !window.isSecureContext && (
                <Hint>
                    There are no notifications, because this address starts with http://.{' '}
                    <ServerGuide /> says how to get https://.
                </Hint>
            )}
        </div>
    );
}

function Insecure({ app }: { app?: OwnApp }) {
    return (
        <Hint>
            This address starts with http://, so browsers don’t install it as an app
            {app ? '. ' : ', and there are no notifications. '}
            {app?.isGuest ? (
                'Whoever runs this Nanocrew can change that.'
            ) : (
                <>
                    <ServerGuide /> says how to get https://.
                </>
            )}
        </Hint>
    );
}

/** For an artifact in Nanocrew's own window, which has no menu of a browser. */
function InAnotherApp({ app }: { app: OwnApp }) {
    return (
        <div className="space-y-3">
            <p className="text-body">
                Open this in your browser and add it there. It can’t be done from inside an app.
            </p>
            <Address app={app} />
            {!app.isGuest && <Beside />}
        </div>
    );
}

/** Apple keeps what an installed app knows apart from the browser. */
function LoginAgain() {
    return (
        <Hint>
            The app doesn’t share this browser’s login, so it asks you to log in once more.
            {mayHavePasskeys(window.location.hostname, window.isSecureContext) &&
                ' If you have a passkey, that’s quick.'}
        </Hint>
    );
}

/** Nobody says for sure what an iPhone brings along. */
function MayAsk({ isGuest }: { isGuest: boolean }) {
    return (
        <Hint>
            {isGuest
                ? 'Keep the link you were sent. The app may ask for it once, if it doesn’t know you yet.'
                : 'The app may ask you to log in once more.'}
        </Hint>
    );
}

/** Chrome and Edge take everything on a site for a part of the app that's installed from it. */
function Beside() {
    return (
        <Hint>
            If Nanocrew itself is installed on this device, Chrome and Edge don’t install this
            beside it. On Android they still offer Create shortcut, which has the same name and icon
            but opens in the browser. For a window of its own, uninstall Nanocrew, add this first,
            and then Nanocrew again.
        </Hint>
    );
}

function OnPhone({ app }: { app?: OwnApp }) {
    // Their page only opens where they joined...
    if (app?.isGuest) {
        return (
            <Hint>
                Open the link you were sent on your phone, and choose Add to Home Screen there. A
                link for one person only works once, so ask for another one.
            </Hint>
        );
    }

    if (isOnlyHere(window.location.hostname)) {
        return (
            <Hint>
                A phone can’t open {window.location.host}, because that address only works on this
                computer. <ServerGuide /> says how to give Nanocrew one that works everywhere.
            </Hint>
        );
    }

    return (
        <div className="space-y-3">
            <p className="text-body">
                Scan this with your phone’s camera and log in there.{' '}
                {app
                    ? 'Then its menu has Add to Home Screen.'
                    : 'Then Settings, under General, says how to install it on that phone.'}
            </p>
            <QrCode text={window.location.origin + (app?.path ?? '')} />
            <Address app={app} />
            {!window.isSecureContext && (
                <Hint>
                    This address starts with http://. An iPhone still puts it on the Home Screen,
                    but Android won’t install it as an app, and no phone gets notifications.
                </Hint>
            )}
        </div>
    );
}

/** Only where Nanocrew or the artifact is, never the page they're on or anything that lets someone in. */
function Address({ app }: { app?: OwnApp }) {
    return <CopyLine label="Address" text={window.location.origin + (app?.path ?? '')} />;
}

function ServerGuide() {
    return (
        <a
            href={SERVER_GUIDE}
            target="_blank"
            rel="noreferrer"
            className="text-link hover:underline"
        >
            Run it on a server
        </a>
    );
}

function Hint({ children }: { children: ReactNode }) {
    return <p className="text-body-sm text-muted-foreground">{children}</p>;
}
