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
import { useEffect, useEffectEvent, useLayoutEffect, useRef } from 'react';
import type { ReactNode, RefObject } from 'react';

import Face from '@/components/Face';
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
import { forgetDictation } from '@/lib/dictation';
import { forgetVoiceChat } from '@/lib/voice-chat';
import { forgetDrafts } from '@/lib/drafts';
import { shortTime } from '@/lib/time';
import type { Archived, ListedGroup, Member, SharedProps, Status } from '@/lib/types';
import { cn } from '@/lib/utils';

const iconLink = cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'text-muted-foreground');

interface Props {
    /** Where someone is, or already on their way to. */
    path: string;
    className?: string;
}

export default function Sidebar({ path, className }: Props) {
    const { props } = usePage<SharedProps>();
    const list = useRef<HTMLUListElement>(null);
    const nanoId = path.match(/^\/nanos\/(\d+)$/)?.[1];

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
            <ul
                ref={list}
                className="relative isolate min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-2"
            >
                <Glider list={list} path={path} />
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
                    onSuccess={() => {
                        forgetDrafts();
                        forgetDictation();
                        forgetVoiceChat();
                    }}
                    className={iconLink}
                >
                    <LogOutIcon />
                </Link>
            </footer>
        </nav>
    );
}

/** The ground under the row that's open. It glides to the next one, so the eye can follow. */
function Glider({ list, path }: { list: RefObject<HTMLUListElement | null>; path: string }) {
    const ground = useRef<HTMLLIElement>(null);

    function place() {
        const row = list.current?.querySelector<HTMLElement>('[aria-current=page]');
        const style = ground.current?.style;

        if (row && style) {
            style.translate = `0 ${row.offsetTop}px`;
            style.height = `${row.offsetHeight}px`;
        }

        style?.setProperty('opacity', row ? '1' : '0');
    }

    // On every render, because a new nano or a longer name can move the rows too...
    useLayoutEffect(place);

    // A window that gets wider shows a list that was hidden...
    const placeAgain = useEffectEvent(place);

    useEffect(() => {
        if (!list.current) {
            return undefined;
        }

        const observer = new ResizeObserver(() => placeAgain());
        observer.observe(list.current);

        return () => observer.disconnect();
    }, [list]);

    return (
        <li
            ref={ground}
            role="presentation"
            data-path={path}
            className="glider absolute inset-x-2 top-0 -z-10 rounded-xl bg-sidebar-accent opacity-0"
        />
    );
}

/** The nanos set aside, folded away until someone looks for one. */
function Shelf({ nanos, path }: { nanos: Archived[]; path: string }) {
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
                            <Face nano={nano} className="size-6" />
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
            face={<Face nano={member} className="size-10" busy={member.status === 'working'} />}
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
            className="flex items-center gap-3 rounded-xl px-2.5 py-2 outline-none not-aria-[current=page]:hover:bg-sidebar-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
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
