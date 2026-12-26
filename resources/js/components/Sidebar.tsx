import { Link, router, usePage } from '@inertiajs/react';
import {
    ArchiveRestoreIcon,
    ArrowDownIcon,
    ArrowUpIcon,
    BotIcon,
    ChevronRightIcon,
    CircleCheckBigIcon,
    ImportIcon,
    PinIcon,
    PinOffIcon,
    PlugIcon,
    PlusIcon,
    SearchIcon,
    SquareKanbanIcon,
    UsersIcon,
} from 'lucide-react';
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent, PointerEvent, ReactNode, RefObject } from 'react';

import AccountMenu from '@/components/AccountMenu';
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
import { hasMany, listCrew, nameOf, pinnedOf, placeBehind, withPin, withPlace } from '@/lib/crew';
import type { Crew, Listed } from '@/lib/crew';
import { useSidebarFolded } from '@/lib/folding';
import { neighbour } from '@/lib/order';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import { shortTime } from '@/lib/time';
import type { Archived, SharedProps, Status } from '@/lib/types';
import { useListDrag } from '@/lib/use-list-drag';
import { cn } from '@/lib/utils';

const iconLink = cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'text-muted-foreground');

const place =
    'flex items-center gap-2 rounded-lg px-3 py-2 text-body outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-sidebar-accent max-md:px-2 pointer-coarse:min-h-10';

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
            <header className="flex flex-wrap items-center gap-x-1 gap-y-2 px-3 pt-[calc(0.75rem+var(--safe-top))] pb-2 max-md:pt-[calc(0.25rem+var(--safe-top))] max-md:pb-0">
                <Link
                    href="/"
                    className="flex min-w-0 flex-1 items-center gap-2.5 px-2 py-1 text-heading3 font-semibold max-md:flex-none pointer-coarse:min-h-10"
                >
                    <Mark />
                    <span className="truncate max-md:sr-only">{props.appName}</span>
                </Link>
                <DropdownMenu>
                    <DropdownMenuTrigger
                        aria-label="Create"
                        className={cn(iconLink, 'max-md:order-last')}
                    >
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
                {/* On a phone it's the title, beside the logo... */}
                <SpaceMenu />
            </header>
            {/* Side by side on a phone, so the list begins higher up... */}
            <div className="mx-2 mb-1 shrink-0 max-md:mx-3 max-md:flex max-md:flex-wrap max-md:justify-between">
                <Link
                    href={`/spaces/${props.space.id}/tasks`}
                    aria-current={path === `/spaces/${props.space.id}/tasks` ? 'page' : undefined}
                    className={place}
                >
                    <SquareKanbanIcon className="size-4 text-muted-foreground" /> Tasks
                </Link>
                <Link
                    href="/approvals"
                    aria-current={path === '/approvals' ? 'page' : undefined}
                    className={place}
                >
                    <CircleCheckBigIcon className="size-4 text-muted-foreground" /> Approvals
                    {props.toApprove > 0 && (
                        <span className="ml-auto font-medium tabular-nums">
                            {props.toApprove}
                            <span className="sr-only"> waiting for you</span>
                        </span>
                    )}
                </Link>
                <Link
                    // From a nano's own page, what they connect starts out as only for that one...
                    href={`/settings/connections${nanoId ? `?nano=${nanoId}` : ''}`}
                    className={place}
                >
                    <PlugIcon className="size-4 text-muted-foreground" /> Connect apps
                </Link>
            </div>
            {/* A search is only for the space it was typed in... */}
            <Chats key={props.space.id} path={path} />
            <SetupList />
            <AccountMenu />
        </nav>
    );
}

/** The nanos and groups of a space, with a field to find one once there are many. */
function Chats({ path }: { path: string }) {
    const { crew, groups, archived } = usePage<SharedProps>().props;
    const [query, setQuery] = useState('');
    const [problem, setProblem] = useState<string>();
    const isSearching = query.trim() !== '';
    const found = listCrew({ crew, groups, archived }, query);
    // What a search finds has an order of its own...
    const pinned = isSearching ? [] : found.chats.filter((chat) => pinnedOf(chat) !== null);
    const { list, dragged, grab, lineAt } = useListDrag<HTMLUListElement>((path, after) =>
        movePin(path, after, setProblem),
    );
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
                        data-id={index < pinned.length ? chat.path : undefined}
                        className={cn('group/row relative', lineAt(index, pinned.length), {
                            'mb-3': index === pinned.length - 1,
                            'opacity-50': chat.path === dragged,
                        })}
                    >
                        <Row
                            chat={chat}
                            selected={path === chat.path}
                            onOpen={clear}
                            onGrab={
                                index < pinned.length
                                    ? (event) => grab(event, chat.path)
                                    : undefined
                            }
                        />
                        <PinButton
                            chat={chat}
                            pinned={pinned.map((other) => other.path)}
                            onProblem={setProblem}
                        />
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

type Say = (problem?: string) => void;

/** What a pin changes, from the props that Inertia hands on without their types. */
function crewIn({ crew, groups }: Record<string, unknown>): Omit<Crew, 'archived'> {
    return { crew: crew as Crew['crew'], groups: groups as Crew['groups'] };
}

function togglePin(chat: Listed, onProblem: Say) {
    const isPinned = pinnedOf(chat) !== null;

    onProblem(undefined);
    inTurn((done) =>
        router.visit(`${chat.path}/pin`, {
            ...inBackground,
            method: isPinned ? 'delete' : 'post',
            only: ['crew', 'groups'],
            optimistic: (props) => withPin(crewIn(props), chat, !isPinned),
            ...orSay(onProblem),
            onFinish: done,
        }),
    );
}

function movePin(path: string, after: string | null, onProblem: Say) {
    onProblem(undefined);
    inTurn((done) =>
        router.visit(`${path}/pin/place`, {
            ...inBackground,
            method: 'put',
            data: placeBehind(after),
            only: ['crew', 'groups'],
            optimistic: (props) => withPlace(crewIn(props), path, after),
            ...orSay(onProblem),
            onFinish: done,
        }),
    );
}

const pinButton =
    'absolute right-1 bottom-1 grid size-7 place-items-center rounded-lg text-muted-foreground outline-none hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:right-0 pointer-coarse:bottom-0 pointer-coarse:size-10';

interface PinButtonProps {
    chat: Listed;
    /** The paths of all that can be put in order, from the top. */
    pinned: string[];
    onProblem: Say;
}

/**
 * Under the time of a row. What's pinned always shows it, and the others once they're pointed at.
 * With several pins it opens a menu that moves them too, for the keyboard.
 */
function PinButton({ chat, pinned, onProblem }: PinButtonProps) {
    const isPinned = pinnedOf(chat) !== null;

    if (pinned.length < 2 || !pinned.includes(chat.path)) {
        return (
            <button
                type="button"
                aria-label={`${isPinned ? 'Unpin' : 'Pin'} ${nameOf(chat)}`}
                className={cn(
                    pinButton,
                    !isPinned && 'opacity-0 group-hover/row:opacity-100 pointer-coarse:opacity-60',
                )}
                onClick={() => togglePin(chat, onProblem)}
            >
                <PinIcon className={cn('size-3.5', isPinned && 'fill-current')} />
            </button>
        );
    }

    const up = neighbour(pinned, chat.path, 'up');
    const down = neighbour(pinned, chat.path, 'down');

    return (
        <DropdownMenu>
            <DropdownMenuTrigger aria-label={`Move or unpin ${nameOf(chat)}`} className={pinButton}>
                <PinIcon className="size-3.5 fill-current" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-40">
                {up !== undefined && (
                    <DropdownMenuItem onClick={() => movePin(chat.path, up, onProblem)}>
                        <ArrowUpIcon /> Move up
                    </DropdownMenuItem>
                )}
                {down !== undefined && (
                    <DropdownMenuItem onClick={() => movePin(chat.path, down, onProblem)}>
                        <ArrowDownIcon /> Move down
                    </DropdownMenuItem>
                )}
                <DropdownMenuItem onClick={() => togglePin(chat, onProblem)}>
                    <PinOffIcon /> Unpin
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

/** The ground under the row that's open. It glides to the next one, so the eye can follow. */
function Glider({ list, path }: { list: RefObject<HTMLUListElement | null>; path: string }) {
    const ground = useRef<HTMLLIElement>(null);

    function place() {
        const row = list.current?.querySelector('[aria-current=page]')?.closest('li');
        const glider = ground.current;

        if (!glider) {
            return;
        }

        if (row) {
            const wasHidden = glider.style.opacity !== '1';

            // It only glides from one row to another, and is there at once when the app opens...
            glider.style.transition = wasHidden ? 'none' : '';
            glider.style.translate = `0 ${row.offsetTop}px`;
            glider.style.height = `${row.offsetHeight}px`;
            glider.style.opacity = '1';

            if (wasHidden) {
                void glider.offsetHeight;
                glider.style.transition = '';
            }
        } else {
            glider.style.opacity = '0';
        }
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
    /** Only for a row that people can move. */
    onGrab?: (event: PointerEvent) => void;
}

function Row({ chat, selected, onOpen, onGrab }: RowProps) {
    if (chat.kind === 'group') {
        const { group } = chat;

        return (
            <RowLink
                href={chat.path}
                selected={selected}
                pinned={group.pinned !== null}
                onOpen={onOpen}
                onGrab={onGrab}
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
            onGrab={onGrab}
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
    onGrab?: (event: PointerEvent) => void;
    face: ReactNode;
    name: string;
    at: string | null;
    status: Status;
    preview: string;
}

function RowLink(props: RowLinkProps) {
    const { href, selected, pinned, onOpen, onGrab, face, name, at, status, preview } = props;

    return (
        <Link
            href={href}
            onStart={onOpen}
            aria-current={selected ? 'page' : undefined}
            // The browser would drag its address instead...
            draggable={onGrab ? false : undefined}
            onPointerDown={onGrab}
            className={cn(
                'flex items-center gap-3 rounded-xl px-2.5 py-2 max-md:py-1.5 outline-none not-aria-[current=page]:hover:bg-sidebar-accent/60 focus-visible:ring-2 focus-visible:ring-ring',
                onGrab && 'select-none [-webkit-touch-callout:none]',
            )}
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
