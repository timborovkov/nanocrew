import { Button } from '@/components/ui/button';
import { install, useInstall } from '@/lib/install';
import type { Way } from '@/lib/install';

const STEPS: Record<Exclude<Way, 'button'>, string> = {
    installed: 'You’re using the installed app.',
    iphone: 'In Safari, tap Share, then Add to Home Screen. In newer versions Share is behind the button with three dots.',
    mac: 'In Safari, open the File menu and choose Add to Dock.',
    insecure: 'A browser only installs it from an address that starts with https://.',
    menu: 'Look for Install or Add to Home screen in your browser’s menu. Chrome and Edge have it.',
};

/** How to put Nanocrew on this device. */
export default function InstallApp() {
    const way = useInstall();

    return way === 'button' ? (
        <Button variant="secondary" onClick={install}>
            Install
        </Button>
    ) : (
        <p className="text-body text-muted-foreground">{STEPS[way]}</p>
    );
}
