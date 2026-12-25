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
import type { Way } from '@/lib/install';

/** What there is to say where there are no steps. */
const WORDS: Partial<Record<Way, string>> = {
    installed: 'You’re using the installed app.',
    added: 'Nanocrew is installed. Open it from your apps.',
    none: 'This browser can’t install it. Chrome and Edge can, and so can Safari on macOS Sonoma or newer.',
};

/** The one place that says how to install Nanocrew. `isMain` if people came for nothing else. */
export default function InstallGuide({ isMain = false }: { isMain?: boolean }) {
    const here = <ThisDevice isMain={isMain} />;

    if (isPhone(navigator.userAgent, navigator.maxTouchPoints)) {
        return here;
    }

    return (
        <div className="space-y-6">
            <Part title="On your phone">
                <OnPhone />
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

function ThisDevice({ isMain }: { isMain: boolean }) {
    const way = useInstall();
    const words = WORDS[way];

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
        return (
            <Hint>
                This address starts with http://, so browsers don’t install it as an app, and there
                are no notifications. <ServerGuide /> says how to get https://.
            </Hint>
        );
    }

    if (way === 'iphone-in-app' || way === 'iphone-elsewhere' || way === 'android-in-app') {
        const isAndroid = way === 'android-in-app';

        return (
            <div className="space-y-3">
                <p className="text-body">
                    Open this in {isAndroid ? 'Chrome' : 'Safari'}. It can’t be installed from here.
                </p>
                <Address />
            </div>
        );
    }

    return (
        <div className="space-y-4">
            {(way === 'mac' || way.startsWith('iphone')) && <LoginAgain />}
            <Steps way={way} />
            {!window.isSecureContext && (
                <Hint>
                    There are no notifications, because this address starts with http://.{' '}
                    <ServerGuide /> says how to get https://.
                </Hint>
            )}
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

function OnPhone() {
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
                Scan this with your phone’s camera and log in there. Then Settings, under General,
                says how to install it on that phone.
            </p>
            <QrCode text={window.location.origin} />
            <Address />
            {!window.isSecureContext && (
                <Hint>
                    This address starts with http://. An iPhone still puts it on the Home Screen,
                    but Android won’t install it as an app, and no phone gets notifications.
                </Hint>
            )}
        </div>
    );
}

/** Only where Nanocrew is, never the page they're on or anything that lets someone in. */
function Address() {
    return <CopyLine label="Address" text={window.location.origin} />;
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
