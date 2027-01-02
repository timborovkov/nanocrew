import { Link, usePage } from '@inertiajs/react';
import { ChevronRightIcon, LogOutIcon } from 'lucide-react';
import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';

import Initial from '@/components/Initial';
import NeedsYou from '@/components/NeedsYou';
import { LateSpinner } from '@/components/Loading';
import PageHeader from '@/components/PageHeader';
import { Button } from '@/components/ui/button';
import { logOut } from '@/lib/log-out';
import { isSettings, isSettingsStart, pageAt, settingsFor } from '@/lib/settings';
import type { SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';
import { useVisiting } from '@/lib/visiting';

/** The list of pages beside the one that's open. On a narrow screen it's a page of its own, and each leads back to it. */
export default function SettingsLayout({ children }: { children: ReactNode }) {
    const { url } = usePage();
    const visiting = useVisiting();
    const path = visiting?.path ?? url;
    // What's chosen changes at once, but a phone only goes there once there's something to show...
    // Whoever leaves the settings still sees this page until then.
    const shown = visiting?.slow && isSettings(path) ? path : url;
    const isStart = isSettingsStart(shown);
    const isLoading = shown !== url;
    const page = pageAt(shown);

    return (
        <div className="flex h-full flex-col">
            <Bar page={page} isStart={isStart} />
            <div className="flex min-h-0 flex-1">
                <Pages current={pageAt(path)?.href} className={cn(!isStart && 'max-lg:hidden')} />
                <div
                    className={cn(
                        'min-w-0 flex-1 overflow-y-auto p-5 md:p-8',
                        isStart && 'max-lg:hidden',
                    )}
                >
                    <div className="@container/settings mx-auto max-w-5xl">
                        {page && !page.isInside && (
                            <h1 className="mb-2 text-heading2 font-semibold max-lg:sr-only">
                                {page.label}
                            </h1>
                        )}
                        {isLoading ? <LateSpinner className="py-16" /> : null}
                        <div hidden={isLoading}>{children}</div>
                    </div>
                </div>
            </div>
        </div>
    );
}

/** Leads back on a narrow screen: to the list, or to the page that this one is inside. */
function Bar({ page, isStart }: { page: ReturnType<typeof pageAt>; isStart: boolean }) {
    if (isStart) {
        return (
            <PageHeader>
                {/* Beside the list, the open page has the title of its own... */}
                <h1 className="text-heading3 font-medium max-md:text-heading1 max-md:font-bold lg:hidden">
                    Settings
                </h1>
                <p className="text-heading3 font-medium max-lg:hidden">Settings</p>
            </PageHeader>
        );
    }

    const isInside = page?.isInside === true;
    // A page of the list has its title below...
    const Title = isInside ? 'h1' : 'p';

    return (
        <PageHeader
            back={isInside ? page : { href: '/settings', label: 'All settings' }}
            backBelow="lg"
        >
            {/* Beside the list, this only says where they are... */}
            <Title className="text-heading3 font-medium max-lg:hidden">Settings</Title>
            <Title className="min-w-0 truncate text-heading3 font-medium lg:hidden">
                {page?.label}
            </Title>
        </PageHeader>
    );
}

function Pages({ current, className }: { current?: string; className?: string }) {
    const { runsInstall, toReplace = [], userName } = usePage<SharedProps>().props;
    const needed = new Set(toReplace);
    const list = useRef<HTMLElement>(null);

    // On a low window, the one that's open can be further down...
    useEffect(() => {
        list.current?.querySelector('[aria-current=page]')?.scrollIntoView({ block: 'nearest' });
    }, [current]);

    return (
        <nav
            ref={list}
            aria-label="Settings"
            className={cn(
                'shrink-0 space-y-5 overflow-y-auto p-4 max-lg:flex-1 max-md:px-5 max-md:pb-8 lg:w-60 lg:border-r lg:px-3',
                className,
            )}
        >
            <p className="flex items-center gap-3.5 px-3 pb-1 md:hidden">
                <Initial name={userName ?? ''} className="size-13 text-heading2" />
                <span className="min-w-0 truncate text-body-lg font-semibold">{userName}</span>
            </p>
            {settingsFor(!!runsInstall).map(({ title, pages }) => (
                <section key={title} aria-label={title}>
                    <h2 className="px-3 pb-1.5 text-label text-muted-foreground">{title}</h2>
                    <ul className="max-lg:divide-y max-lg:overflow-hidden max-lg:rounded-xl max-lg:bg-card lg:space-y-px">
                        {pages.map(({ href, label, Icon }) => (
                            <li key={href}>
                                <Link
                                    href={href}
                                    aria-current={href === current ? 'page' : undefined}
                                    className="group/page flex items-center gap-3 px-3 py-2.5 text-body outline-none max-md:min-h-13 max-md:gap-3.5 max-md:px-4 hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset lg:gap-2.5 lg:rounded-lg lg:py-1.5 lg:aria-[current=page]:bg-accent lg:aria-[current=page]:font-medium"
                                >
                                    <Icon className="size-4 shrink-0 text-muted-foreground lg:group-aria-[current=page]/page:text-foreground" />
                                    <span className="flex-1">{label}</span>
                                    {needed.has(href) && <NeedsYou />}
                                    <ChevronRightIcon className="size-4 text-muted-foreground lg:hidden" />
                                </Link>
                            </li>
                        ))}
                    </ul>
                </section>
            ))}
            <Button
                variant="secondary"
                size="lg"
                className="w-full max-md:h-12 max-md:rounded-xl md:hidden"
                onClick={logOut}
            >
                <LogOutIcon />
                Log out
            </Button>
        </nav>
    );
}
