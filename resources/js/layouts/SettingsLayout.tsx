import { Link, usePage } from '@inertiajs/react';
import { ChevronRightIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import { LateSpinner } from '@/components/Loading';
import PageHeader from '@/components/PageHeader';
import { segment, segments } from '@/components/ui/segment-variants';
import { isSettings, isSettingsStart, sectionsAt, settingsFor, tabAt } from '@/lib/settings';
import type { SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';
import { useVisiting } from '@/lib/visiting';

/** The tabs beside the page. On a phone they're a page of their own, and each tab leads back to it. */
export default function SettingsLayout({ children }: { children: ReactNode }) {
    const { url, props } = usePage<SharedProps>();
    const visiting = useVisiting();
    const path = visiting?.path ?? url;
    // What's chosen changes at once, but a phone only goes there once there's something to show...
    const shown = visiting?.slow ? path : url;
    const isStart = isSettingsStart(shown);
    const isLoading = !!visiting?.slow && isSettings(path);
    const current = tabAt(path);

    return (
        <div className="flex h-full flex-col">
            <PageHeader back={isStart ? undefined : { href: '/settings', label: 'All settings' }}>
                <h1 className="min-w-0 truncate text-heading3 font-medium">
                    <span className={cn(!isStart && 'max-md:hidden')}>Settings</span>
                    {!isStart && <span className="md:hidden">{tabAt(shown)?.label}</span>}
                </h1>
            </PageHeader>
            <div className="flex min-h-0 flex-1">
                <nav
                    aria-label="Settings"
                    className={cn(
                        'shrink-0 space-y-4 overflow-y-auto p-3 max-md:flex-1 md:w-52',
                        !isStart && 'max-md:hidden',
                    )}
                >
                    {settingsFor(!!props.runsInstall).map(({ title, tabs }) => (
                        <section key={title} aria-label={title}>
                            <h2 className="px-3 py-1 text-label text-muted-foreground">{title}</h2>
                            <ul>
                                {tabs.map(({ label, sections }) => (
                                    <li key={label}>
                                        <Link
                                            href={sections[0].href}
                                            aria-current={
                                                label === current?.label ? 'page' : undefined
                                            }
                                            className="flex items-center rounded-lg px-3 py-1.5 text-body outline-none focus-visible:ring-2 focus-visible:ring-ring max-md:hover:bg-accent md:text-muted-foreground md:hover:text-foreground md:aria-[current=page]:bg-accent md:aria-[current=page]:text-foreground pointer-coarse:min-h-10"
                                        >
                                            <span className="flex-1">{label}</span>
                                            <ChevronRightIcon className="size-4 text-muted-foreground md:hidden" />
                                        </Link>
                                    </li>
                                ))}
                            </ul>
                        </section>
                    ))}
                </nav>
                <div
                    className={cn(
                        'min-w-0 flex-1 overflow-y-auto p-5 md:p-8',
                        isStart && 'max-md:hidden',
                    )}
                >
                    <div className="max-w-xl">
                        <Sections path={path} />
                        {isLoading ? <LateSpinner className="py-16" /> : null}
                        <div hidden={isLoading}>{children}</div>
                    </div>
                </div>
            </div>
        </div>
    );
}

function Sections({ path }: { path: string }) {
    const sections = sectionsAt(path);

    if (sections.length === 0) {
        return null;
    }

    return (
        <nav aria-label="In this tab" className="mb-6 overflow-x-auto">
            <ul className={segments}>
                {sections.map(({ href, label, isOpen }) => (
                    <li key={href}>
                        <Link
                            href={href}
                            aria-current={isOpen ? 'page' : undefined}
                            className={cn(
                                segment,
                                'outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset aria-[current=page]:bg-background aria-[current=page]:text-foreground',
                            )}
                        >
                            {label}
                        </Link>
                    </li>
                ))}
            </ul>
        </nav>
    );
}
