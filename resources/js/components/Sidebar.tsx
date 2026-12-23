import { Link, router, usePage } from '@inertiajs/react';
import {
    ArchiveRestoreIcon,
    ChevronRightIcon,
    LogOutIcon,
    PlugIcon,
    PlusIcon,
    SettingsIcon,
} from 'lucide-react';

import Glyph from '@/components/Glyph';
import SpaceMenu from '@/components/spaces/SpaceMenu';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { forgetDrafts } from '@/lib/drafts';
import { shortTime } from '@/lib/time';
import type { Archived, Member, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

const iconLink = cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'text-muted-foreground');

export default function Sidebar({ className }: { className?: string }) {
    const { props, url } = usePage<SharedProps>();
    const path = url.split('?')[0];
    const nanoId = path?.match(/^\/nanos\/(\d+)$/)?.[1];

    return (
        <nav
            aria-label="Your crew"
            className={cn(
                'flex min-h-0 flex-col border-r border-sidebar-border bg-sidebar',
                className,
            )}
        >
            <header className="flex items-center gap-1 px-3 pt-3 pb-2">
                <Link
                    href="/"
                    className="flex-1 truncate px-2 py-1 text-heading3 pointer-coarse:py-2.5 font-semibold"
                >
                    {props.appName}
                </Link>
                <Link href="/nanos/new" aria-label="New nano" className={iconLink}>
                    <PlusIcon />
                </Link>
            </header>
            <SpaceMenu />
            <ul className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-2">
                {props.crew.map((member) => (
                    <li key={member.id}>
                        <Row member={member} selected={path === `/nanos/${member.id}`} />
                    </li>
                ))}
                {props.crew.length === 0 && (
                    <li className="px-3 py-2 text-body text-muted-foreground">No nanos yet.</li>
                )}
            </ul>
            {props.archived.length > 0 && <Shelf nanos={props.archived} path={path} />}
            <Link
                // From a nano's own page, what they connect starts out as only for that one...
                href={`/settings/connections${nanoId ? `?nano=${nanoId}` : ''}`}
                className="mx-3 mt-2 flex shrink-0 items-center gap-2 rounded-lg px-2 py-2 pointer-coarse:min-h-10 text-body outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring"
            >
                <PlugIcon className="size-4 text-muted-foreground" /> Connect apps
            </Link>
            <footer className="flex items-center gap-1 px-3 py-2">
                <span className="min-w-0 flex-1 truncate px-2 text-body-sm text-muted-foreground">
                    {props.userName}
                </span>
                <Link href="/settings/appearance" aria-label="Settings" className={iconLink}>
                    <SettingsIcon />
                </Link>
                <Link
                    href="/logout"
                    method="post"
                    as="button"
                    aria-label="Log out"
                    onSuccess={forgetDrafts}
                    className={iconLink}
                >
                    <LogOutIcon />
                </Link>
            </footer>
        </nav>
    );
}

/** The nanos set aside, folded away until someone looks for one. */
function Shelf({ nanos, path }: { nanos: Archived[]; path: string | undefined }) {
    return (
        <details className="group/shelf shrink-0 px-2">
            <summary className="flex cursor-pointer list-none items-center gap-1 rounded-lg px-3 py-2 text-body-sm text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
                <ChevronRightIcon className="size-3.5 group-open/shelf:rotate-90" />
                Archived
            </summary>
            <ul className="max-h-56 overflow-y-auto pb-1">
                {nanos.map((nano) => (
                    <li key={nano.id} className="flex items-center gap-1">
                        <Link
                            href={`/nanos/${nano.id}`}
                            aria-current={path === `/nanos/${nano.id}` ? 'page' : undefined}
                            className="flex min-w-0 flex-1 items-center gap-3 rounded-lg px-3 py-1.5 outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-sidebar-accent"
                        >
                            <Glyph seed={nano.glyph} color={nano.color} className="size-6" />
                            <span className="truncate text-body text-muted-foreground">
                                {nano.name}
                            </span>
                        </Link>
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label={`Restore ${nano.name}`}
                            className="text-muted-foreground"
                            onClick={() =>
                                router.delete(`/nanos/${nano.id}/archive`, {
                                    preserveScroll: true,
                                    preserveState: true,
                                })
                            }
                        >
                            <ArchiveRestoreIcon />
                        </Button>
                    </li>
                ))}
            </ul>
        </details>
    );
}

const activity = {
    ready: '',
    working: 'Working',
    waiting: 'Needs your OK',
};

function Row({ member, selected }: { member: Member; selected: boolean }) {
    return (
        <Link
            href={`/nanos/${member.id}`}
            aria-current={selected ? 'page' : undefined}
            className="flex items-center gap-3 rounded-lg px-2.5 py-2 outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-sidebar-accent"
        >
            <Glyph
                seed={member.glyph}
                color={member.color}
                className="size-8"
                busy={member.status === 'working'}
            />
            <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-2">
                    <span className="min-w-0 flex-1 truncate text-body font-medium">
                        {member.name}
                    </span>
                    {member.at && (
                        <time
                            dateTime={member.at}
                            className="shrink-0 text-label text-muted-foreground"
                        >
                            {shortTime(member.at)}
                        </time>
                    )}
                </span>
                <span
                    className={cn('block truncate text-body-sm text-muted-foreground', {
                        'text-status-working': member.status === 'working',
                        'text-warning': member.status === 'waiting',
                    })}
                >
                    {activity[member.status] || member.preview || member.role || 'Say hello'}
                </span>
            </span>
        </Link>
    );
}
