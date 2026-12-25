import { Link, router, usePage } from '@inertiajs/react';
import {
    ArchiveRestoreIcon,
    BotIcon,
    ChevronRightIcon,
    ImportIcon,
    LogOutIcon,
    PinIcon,
    PlugIcon,
    PlusIcon,
    SearchIcon,
    SettingsIcon,
    SquareKanbanIcon,
    UsersIcon,
} from 'lucide-react';
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent, ReactNode, RefObject } from 'react';

import Face from '@/components/Face';
import GroupFace from '@/components/groups/GroupFace';
import { Mark } from '@/components/Logo';
import Problem from '@/components/Problem';
import { HideSidebar } from '@/components/SidebarButton';
import SpaceMenu from '@/components/spaces/SpaceMenu';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import SetupList from '@/components/welcome/SetupList';
import { hasMany, listCrew, nameOf, pinnedOf, withPin } from '@/lib/crew';
import type { Listed } from '@/lib/crew';
import { forgetDictation } from '@/lib/dictation';
import { forgetVoiceChat } from '@/lib/voice-chat';
import { forgetDrafts } from '@/lib/drafts';
import { useSidebarFolded } from '@/lib/folding';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import { shortTime } from '@/lib/time';
import type { Archived, SharedProps, Status } from '@/lib/types';
import { cn } from '@/lib/utils';

const iconLink = cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'text-muted-foreground');

interface Props {
    /** Where someone is, or already on their way to. */
    path: string;
    className?: string;
}

export default function Sidebar({ path, className }: Props) {
    const { props } = usePage<SharedProps>();
    const isFolded = useSidebarFolded();
    const nanoId = path.match(/^\/nanos\/(\d+)$/)?.[1];

    return (
        <nav
            aria-label="Your crew"
            data-folded={isFolded || undefined}
            className={cn('sidebar flex min-h-0 flex-col bg-sidebar', className)}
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
                <HideSidebar />
            </header>
            <SpaceMenu />
            <Link
                href={`/spaces/${props.space.id}/tasks`}
                aria-current={path === `/spaces/${props.space.id}/tasks` ? 'page' : undefined}
                className="mx-2 mb-1 flex shrink-0 items-center gap-2 rounded-lg px-3 py-2 pointer-coarse:min-h-10 text-body outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-sidebar-accent"
            >
                <SquareKanbanIcon className="size-4 text-muted-foreground" /> Tasks
            </Link>
            {/* A search is only for the space it was typed in... */}
            <Chats key={props.space.id} path={path} />
            <SetupList />
            {/* The list above has it until there's one... */}
            {props.setup?.has_app !== false && (
                <Link
                    // From a nano's own page, what they connect starts out as only for that one...
                    href={`/settings/connections${nanoId ? `?nano=${nanoId}` : ''}`}
                    className="mx-3 mt-2 flex shrink-0 items-center gap-2 rounded-lg px-2 py-2 pointer-coarse:min-h-10 text-body outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring"
                >
                    <PlugIcon className="size-4 text-muted-foreground" /> Connect apps
                </Link>
            )}
            <footer className="flex items-center gap-1 px-3 py-2">
                <span className="min-w-0 flex-1 truncate px-2 text-body-sm text-muted-foreground">
                    {props.userName}
                </span>
                <Link href="/settings" aria-label="Settings" className={iconLink}>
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

/** The nanos and groups of a space, with a field to find one once there are many. */
function Chats({ path }: { path: string }) {
    const { crew, groups, archived } = usePage<SharedProps>().props;
    const list = useRef<HTMLUListElement>(null);
    const [query, setQuery] = useState('');
    const [problem, setProblem] = useState<string>();
    const isSearching = query.trim() !== '';
    const found = listCrew({ crew, groups, archived }, query);
    const lastPinned = found.chats.findLastIndex((chat) => pinnedOf(chat) !== null);
    const clear = () => setQuery('');

    function press(event: KeyboardEvent) {
        // Enter also ends a word in Japanese or Chinese...
        if (event.nativeEvent.isComposing) {
            return;
        }

        if (event.key === 'Escape') {
            clear();
        }

        const first = found.chats[0]?.path ?? found.archived.map(({ id }) => `/nanos/${id}`)[0];

        if (event.key === 'Enter' && isSearching && first) {
            router.visit(first, { onStart: clear });
        }
    }

    return (
        <>
            {(isSearching || hasMany({ crew, groups, archived })) && (
                <div className="relative mx-2 mb-2 shrink-0">
                    <SearchIcon
                        aria-hidden="true"
                        className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
                    />
                    <Input
                        type="search"
                        aria-label="Search nanos and groups"
                        placeholder="Search"
                        autoComplete="off"
                        className="border-transparent bg-sidebar-accent/60 pl-9 dark:bg-sidebar-accent/60"
                        value={query}
                        onChange={(event) => setQuery(event.target.value)}
                        onKeyDown={press}
                    />
                </div>
            )}
            {problem && (
                <div className="mx-2 mb-2 shrink-0 px-3">
                    <Problem text={problem} />
                </div>
            )}
            <ul
                ref={list}
                className="relative isolate min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-2"
            >
                <Glider list={list} path={path} />
                {found.chats.map((chat, index) => (
                    <li
                        key={chat.path}
                        className={cn('group/row relative', {
                            'mb-3': index === lastPinned && !isSearching,
                        })}
                    >
                        <Row chat={chat} selected={path === chat.path} onOpen={clear} />
                        <PinButton chat={chat} onProblem={setProblem} />
                    </li>
                ))}
                {crew.length === 0 && !isSearching && (
                    <li className="px-3 py-2 text-body text-muted-foreground">No nanos yet.</li>
                )}
                {isSearching && found.chats.length + found.archived.length === 0 && (
                    <li className="px-3 py-2 text-body text-muted-foreground">
                        <span role="status">Nothing matches.</span>
                    </li>
                )}
            </ul>
            {found.archived.length > 0 && (
                <Shelf
                    // Open while it has something they search for...
                    key={isSearching ? 'found' : 'all'}
                    open={isSearching}
                    nanos={found.archived}
                    path={path}
                    onOpen={clear}
                />
            )}
        </>
    );
}

/** Under the time of a row. What's pinned always shows it, and the others once they're pointed at. */
function PinButton({ chat, onProblem }: { chat: Listed; onProblem: (problem?: string) => void }) {
    const isPinned = pinnedOf(chat) !== null;

    function toggle() {
        onProblem(undefined);
        inTurn((done) =>
            router.visit(`${chat.path}/pin`, {
                ...inBackground,
                method: isPinned ? 'delete' : 'post',
                only: ['crew', 'groups'],
                optimistic: (props) => withPin(props as unknown as SharedProps, chat, !isPinned),
                ...orSay(onProblem),
                onFinish: done,
            }),
        );
    }

    return (
        <button
            type="button"
            aria-label={`${isPinned ? 'Unpin' : 'Pin'} ${nameOf(chat)}`}
            className={cn(
                'absolute right-1 bottom-1 grid size-7 place-items-center rounded-lg text-muted-foreground outline-none hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:right-0 pointer-coarse:bottom-0 pointer-coarse:size-10',
                !isPinned && 'opacity-0 group-hover/row:opacity-100 pointer-coarse:opacity-60',
            )}
            onClick={toggle}
        >
            <PinIcon className={cn('size-3.5', isPinned && 'fill-current')} />
        </button>
    );
}

/** The ground under the row that's open. It glides to the next one, so the eye can follow. */
function Glider({ list, path }: { list: RefObject<HTMLUListElement | null>; path: string }) {
    const ground = useRef<HTMLLIElement>(null);

    function place() {
        const row = list.current?.querySelector('[aria-current=page]')?.closest('li');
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
function Shelf({
    nanos,
    path,
    open,
    onOpen,
}: {
    nanos: Archived[];
    path: string;
    open: boolean;
    onOpen: () => void;
}) {
    return (
        <details open={open} className="group/shelf shrink-0 px-2">
            <summary className="flex cursor-pointer list-none items-center gap-1 rounded-lg px-3 py-2 text-body-sm text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden">
                <ChevronRightIcon className="size-3.5 group-open/shelf:rotate-90" />
                Archived
            </summary>
            <ul className="max-h-56 overflow-y-auto pb-1">
                {nanos.map((nano) => (
                    <li key={nano.id} className="flex items-center gap-1">
                        <Link
                            href={`/nanos/${nano.id}`}
                            onStart={onOpen}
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

interface RowProps {
    chat: Listed;
    selected: boolean;
    onOpen: () => void;
}

function Row({ chat, selected, onOpen }: RowProps) {
    if (chat.kind === 'group') {
        const { group } = chat;

        return (
            <RowLink
                href={chat.path}
                selected={selected}
                pinned={group.pinned !== null}
                onOpen={onOpen}
                face={<GroupFace members={group.members} busy={group.working} />}
                name={group.name}
                at={group.at}
                status={group.status}
                preview={group.preview || group.members.map(({ name }) => name).join(', ')}
            />
        );
    }

    const { nano } = chat;

    return (
        <RowLink
            href={chat.path}
            selected={selected}
            pinned={nano.pinned !== null}
            onOpen={onOpen}
            face={<Face nano={nano} className="size-10" busy={nano.status === 'working'} />}
            name={nano.name}
            at={nano.at}
            status={nano.status}
            preview={nano.preview || nano.role || 'Say hello'}
        />
    );
}

interface RowLinkProps {
    href: string;
    selected: boolean;
    pinned: boolean;
    onOpen: () => void;
    face: ReactNode;
    name: string;
    at: string | null;
    status: Status;
    preview: string;
}

function RowLink(props: RowLinkProps) {
    const { href, selected, pinned, onOpen, face, name, at, status, preview } = props;

    return (
        <Link
            href={href}
            onStart={onOpen}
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
                    className={cn(
                        'block truncate text-body-sm text-muted-foreground pointer-coarse:pr-8',
                        {
                            // Room for the pin...
                            'pr-6': pinned,
                            'group-hover/row:pr-6 group-has-[button:focus-visible]/row:pr-6':
                                !pinned,
                            'text-status-working': status === 'working',
                            'text-warning': status === 'waiting' || status === 'takeover',
                        },
                    )}
                >
                    {activity[status] || preview}
                </span>
            </span>
        </Link>
    );
}
