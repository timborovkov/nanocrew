import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import InstallDialog from '@/components/install/InstallDialog';
import { Button } from '@/components/ui/button';
import { cancelDictation, useDictation } from '@/lib/dictation';
import { useInstallOffer, usePushOffer } from '@/lib/device-offers';
import { useReachable } from '@/lib/online';
import { useSharing } from '@/lib/share';
import { onHold } from '@/lib/spending';
import type { SharedProps } from '@/lib/types';
import { useIsOld } from '@/lib/updates';
import { useHeld } from '@/lib/worker';

interface Notice {
    text: string;
    button?: string;
    onClick?: () => void;
    isBusy?: boolean;
    onDismiss?: () => void;
    dismiss?: string;
}

/** A line above everything, for what's going on with the app itself. */
export default function AppNotice() {
    const [isInstalling, setIsInstalling] = useState(false);
    // It only matters when nothing else does...
    const offer = useOffer(() => setIsInstalling(true));
    const notice = useNotice() ?? offer;

    return (
        <div role="status" className="shrink-0 print:hidden">
            {notice && (
                <div className="flex items-center justify-center gap-3 border-b bg-card pt-[calc(0.5rem+var(--safe-top))] pr-[calc(1rem+var(--safe-right))] pb-2 pl-[calc(1rem+var(--safe-left))] text-body-sm">
                    <p>{notice.text}</p>
                    {notice.button && (
                        <Button
                            variant="secondary"
                            size="sm"
                            disabled={notice.isBusy}
                            onClick={notice.onClick}
                        >
                            {notice.button}
                        </Button>
                    )}
                    {notice.onDismiss && (
                        <Button variant="ghost" size="sm" onClick={notice.onDismiss}>
                            {notice.dismiss ?? 'Dismiss'}
                        </Button>
                    )}
                </div>
            )}
            <InstallDialog open={isInstalling} onOpenChange={setIsInstalling} />
        </div>
    );
}

/** What Nanocrew could do for them on this device. Each is offered once in a browser. */
function useOffer(showInstall: () => void): Notice | undefined {
    const push = usePushOffer();
    const install = useInstallOffer();

    if (push) {
        return {
            text: push.error ?? 'Hear when a nano needs you.',
            button: push.turnOn && 'Turn on',
            onClick: push.turnOn,
            isBusy: push.isBusy,
            onDismiss: push.turnDown,
            dismiss: 'Not now',
        };
    }

    return (
        install && {
            text: 'Install Nanocrew to hear when a nano needs you.',
            button: 'Show me',
            onClick: () => {
                // An iPhone never says whether it was done...
                install.settle();
                showInstall();
            },
            onDismiss: install.settle,
            dismiss: 'Not now',
        }
    );
}

/** The one that matters most right now. */
function useNotice(): Notice | undefined {
    const page = usePage<SharedProps>();
    const path = page.url.split('?')[0];
    const hold = onHold(page.props.onHold);
    const isReachable = useReachable();
    const held = useHeld();
    const { shares } = useSharing();
    const isOld = useIsOld();
    const dictation = useDictation();

    if (!isReachable) {
        return { text: 'Can’t reach Nanocrew. What you type in a chat is kept.' };
    }

    // Nothing else can be said before this is dealt with, and its chat may be gone...
    if (dictation?.canRetry && !dictation.isOpen) {
        return {
            text: `What you said to ${dictation.name} isn’t written down yet.`,
            button: 'Open chat',
            onClick: () => router.visit(dictation.chat),
            onDismiss: cancelDictation,
        };
    }

    if (held) {
        return {
            text: 'Your notification is on another page. Finish here first, or what you haven’t saved is lost.',
            button: 'Open it',
            onClick: () => router.visit(held),
        };
    }

    if (shares.length > 0 && path !== '/share') {
        return {
            text: 'What you shared is waiting for a chat.',
            button: 'Choose one',
            onClick: () => router.visit('/share'),
        };
    }

    if (isOld) {
        return {
            text: 'Nanocrew was updated. Reload when you’re done here.',
            button: 'Reload',
            onClick: () => window.location.reload(),
        };
    }

    // The page about usage says it itself...
    return hold && path !== '/settings/usage'
        ? { text: hold, button: 'Change this', onClick: () => router.visit('/settings/usage') }
        : undefined;
}
