import { Link, router, usePage } from '@inertiajs/react';
import {
    ArchiveRestoreIcon,
    BotIcon,
    ChevronRightIcon,
    ImportIcon,
    LogOutIcon,
    PlugIcon,
    PlusIcon,
    SettingsIcon,
    SquareKanbanIcon,
    UsersIcon,
} from 'lucide-react';
import type { ReactNode } from 'react';

import Glyph from '@/components/Glyph';
import GroupFace from '@/components/groups/GroupFace';
import { Mark } from '@/components/Logo';
import SpaceMenu from '@/components/spaces/SpaceMenu';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { forgetDrafts } from '@/lib/drafts';
import { shortTime } from '@/lib/time';
import type { Archived, ListedGroup, Member, SharedProps, Status } from '@/lib/types';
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
            <header className="flex items-center gap-1 px-3 pt-[calc(0.75rem+var(--safe-top))] pb-2">
                <Link
                    href="/"
                    className="flex min-w-0 flex-1 items-center gap-2.5 px-2 py-1 text-heading3 pointer-coarse:py-2.5 font-semibold"
                >
                    <Mark />
                    <span className="truncate">{props.appName}</span>
                </Link>
                <DropdownMenu>
                    <DropdownMenuTrigger aria-label="Create" className={iconLink}>
                        <PlusIcon />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-40">
                        <DropdownMenuItem onClick={() => router.visit('/nanos/new')}>
                            <BotIcon />
                            New nano
                        </DropdownMenuItem>
                        <DropdownMenuItem onClick={() => router.visit('/groups/new')}>
                            <UsersIcon />
                            New group
                        </DropdownMenuItem>
                        <DropdownMenuItem onClick={() => router.visit('/import')}>
                            <ImportIcon />
                            Import
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </header>
            <SpaceMenu />
            <Link
                href={`/spaces/${props.space.id}/tasks`}
                aria-current={path === `/spaces/${props.space.id}/tasks` ? 'page' : undefined}
                className="mx-2 mb-1 flex shrink-0 items-center gap-2 rounded-lg px-3 py-2 pointer-coarse:min-h-10 text-body outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-sidebar-accent"
            >
                <SquareKanbanIcon className="size-4 text-muted-foreground" /> Tasks
            </Link>
            <ul className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-2">
                {props.crew.map((member) => (
                    <li key={member.id}>
                        <Row member={member} selected={path === `/nanos/${member.id}`} />
                    </li>
                ))}
                {props.groups.map((group) => (
                    <li key={`group-${group.id}`}>
                        <GroupRow group={group} selected={path === `/groups/${group.id}`} />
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
    takeover: 'Needs you',
};

function Row({ member, selected }: { member: Member; selected: boolean }) {
    return (
        <RowLink
            href={`/nanos/${member.id}`}
            selected={selected}
            face={
                <Glyph
                    seed={member.glyph}
                    color={member.color}
                    className="size-8"
                    busy={member.status === 'working'}
                />
            }
            name={member.name}
            at={member.at}
            status={member.status}
            preview={member.preview || member.role || 'Say hello'}
        />
    );
}

function GroupRow({ group, selected }: { group: ListedGroup; selected: boolean }) {
    return (
        <RowLink
            href={`/groups/${group.id}`}
            selected={selected}
            face={<GroupFace members={group.members} busy={group.working} />}
            name={group.name}
            at={group.at}
            status={group.status}
            preview={group.preview || group.members.map(({ name }) => name).join(', ')}
        />
    );
}

interface RowLinkProps {
    href: string;
    selected: boolean;
    face: ReactNode;
    name: string;
    at: string | null;
    status: Status;
    preview: string;
}

function RowLink({ href, selected, face, name, at, status, preview }: RowLinkProps) {
    return (
        <Link
            href={href}
            aria-current={selected ? 'page' : undefined}
            className="flex items-center gap-3 rounded-lg px-2.5 py-2 outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-sidebar-accent"
        >
            {face}
            <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-2">
                    <span className="min-w-0 flex-1 truncate text-body font-medium">{name}</span>
                    {at && (
                        <time dateTime={at} className="shrink-0 text-label text-muted-foreground">
                            {shortTime(at)}
                        </time>
                    )}
                </span>
                <span
                    className={cn('block truncate text-body-sm text-muted-foreground', {
                        'text-status-working': status === 'working',
                        'text-warning': status === 'waiting' || status === 'takeover',
                    })}
                >
                    {activity[status] || preview}
                </span>
            </span>
        </Link>
    );
}
