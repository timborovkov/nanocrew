import { Link, usePage } from '@inertiajs/react';
import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';

import { LoadingRows } from '@/components/Loading';
import PageHeader from '@/components/PageHeader';
import type { SharedProps } from '@/lib/types';
import { useVisiting } from '@/lib/visiting';

/** Add a settings page here, and its route in `src/routes/web.rs`. */
const PAGES: { href: string; label: string; forOwner?: boolean }[] = [
    { href: '/settings/appearance', label: 'Appearance' },
    { href: '/settings/login', label: 'Login' },
    { href: '/settings/space', label: 'Space' },
    { href: '/settings/connections', label: 'Connections' },
    { href: '/settings/memory', label: 'Memory' },
    { href: '/settings/skills', label: 'Skills' },
    { href: '/settings/models', label: 'Models' },
    // These count for the whole install, so only whoever runs that sees them...
    { href: '/settings/computers', label: 'Computers', forOwner: true },
    { href: '/settings/backups', label: 'Backups', forOwner: true },
    { href: '/settings/sso', label: 'Single sign-on', forOwner: true },
    { href: '/settings/usage', label: 'Usage' },
    { href: '/settings/approvals', label: 'Approvals' },
    { href: '/settings/search', label: 'Web search' },
    { href: '/settings/voice', label: 'Voice' },
    { href: '/settings/meetings', label: 'Meetings' },
    { href: '/settings/calls', label: 'Calls' },
    { href: '/settings/messaging', label: 'Messaging' },
    { href: '/settings/notifications', label: 'Notifications' },
    { href: '/settings/timezone', label: 'Timezone' },
];

export default function SettingsLayout({ children }: { children: ReactNode }) {
    const { url, props } = usePage<SharedProps>();
    const pages = PAGES.filter(({ forOwner }) => !forOwner || props.runsInstall);
    const visiting = useVisiting();
    const path = visiting?.path ?? url;
    const tabs = useRef<HTMLElement>(null);

    useEffect(() => {
        // On a phone the tabs don't all fit, and the one they're on may be past the edge...
        tabs.current
            ?.querySelector('[aria-current=page]')
            ?.scrollIntoView({ block: 'nearest', inline: 'center' });
    }, [path]);

    return (
        <div className="flex h-full flex-col">
            <PageHeader>
                <h1 className="text-heading3 font-medium">Settings</h1>
            </PageHeader>
            <div className="flex min-h-0 flex-1 flex-col md:flex-row">
                <nav
                    ref={tabs}
                    aria-label="Settings"
                    className="flex gap-1 overflow-x-auto p-3 md:w-52 md:flex-col"
                >
                    {pages.map(({ href, label }) => (
                        <Link
                            key={href}
                            href={href}
                            aria-current={path.startsWith(href) ? 'page' : undefined}
                            className="rounded-lg px-3 py-1.5 text-body whitespace-nowrap text-muted-foreground hover:text-foreground pointer-coarse:py-2.5 aria-[current=page]:bg-accent aria-[current=page]:text-foreground"
                        >
                            {label}
                        </Link>
                    ))}
                </nav>
                <div className="min-w-0 flex-1 overflow-y-auto p-5 md:p-8">
                    <div className="max-w-xl">
                        {visiting?.slow && path.startsWith('/settings/') ? <LoadingRows /> : null}
                        <div hidden={visiting?.slow && path.startsWith('/settings/')}>
                            {children}
                        </div>
                    </div>
                </div>
            </div>
        </div>
    );
}
