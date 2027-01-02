import { Link, router, usePage } from '@inertiajs/react';
import {
    ArchiveIcon,
    ArrowDownIcon,
    ArrowUpIcon,
    BotIcon,
    ImportIcon,
    PinIcon,
    PinOffIcon,
    PlusIcon,
    SearchIcon,
    TextSearchIcon,
    UsersIcon,
} from 'lucide-react';
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent, PointerEvent, ReactNode, RefObject } from 'react';

import AppIcon from '@/components/artifacts/AppIcon';
import Dock from '@/components/Dock';
import Face from '@/components/Face';
import GroupFace from '@/components/groups/GroupFace';
import { Mark } from '@/components/Logo';
import Problem from '@/components/Problem';
import { HideSidebar } from '@/components/SidebarButton';
import SideChats from '@/components/SideChats';
import SwipeRow from '@/components/SwipeRow';
import SpaceMenu from '@/components/spaces/SpaceMenu';
import { buttonVariants } from '@/components/ui/button-variants';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import SetupList from '@/components/welcome/SetupList';
import {
    addressOf,
    hasMany,
    listCrew,
    nameOf,
    pinnedOf,
    placeBehind,
    withPin,
    withPlace,
} from '@/lib/crew';
import type { Crew, Listed } from '@/lib/crew';
import { useSidebarFolded } from '@/lib/folding';
import { neighbour } from '@/lib/order';
import { isMac } from '@/lib/platform';
import { archive } from '@/lib/archive';
import { KINDS } from '@/lib/artifacts';
import { followPointer } from '@/lib/drag';
import { inBackground, inTurn, orSay } from '@/lib/saves';
import { SEARCH, searchFor } from '@/lib/chat-search';
import { shortTime } from '@/lib/time';
import { useTouch } from '@/lib/touch';
import type { Member, SharedProps, Status } from '@/lib/types';
import { useListDrag } from '@/lib/use-list-drag';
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

    return (
        <nav
            aria-label="Your crew"
            data-folded={isFolded || undefined}
            className={cn(
                'sidebar flex min-h-0 flex-col bg-sidebar max-md:bg-background',
                className,
            )}
        >
            <header className="flex items-center gap-x-1 gap-y-2 px-3 pt-[calc(0.75rem+var(--safe-top))] pb-2 max-md:px-5 md:flex-wrap max-md:pt-[calc(0.5rem+var(--safe-top))] max-md:pb-3">
                <Link
                    href="/"
                    className="flex min-w-0 flex-1 items-center gap-2.5 px-2 py-1 text-heading3 font-semibold max-md:hidden pointer-coarse:min-h-10"
                >
                    <Mark />
                    <span className="truncate">{props.appName}</span>
                </Link>
                <Link
                    href={SEARCH}
                    aria-label="Search all chats"
                    aria-keyshortcuts="Control+K Meta+K"
                    title={`Search all chats (${isMac() ? '⌘K' : 'Ctrl+K'})`}
                    aria-current={path === SEARCH ? 'page' : undefined}
                    className={cn(iconLink, 'max-md:ml-auto max-md:text-foreground')}
                >
                    <TextSearchIcon className="max-md:size-6" />
                </Link>
                <DropdownMenu>
                    <DropdownMenuTrigger
                        aria-label="Create"
                        className={cn(iconLink, 'max-md:-mr-2 max-md:text-foreground')}
                    >
                        <PlusIcon className="max-md:size-6" />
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
                {/* On a phone it's the title... */}
                <SpaceMenu />
            </header>
            {/* A search is only for the space it was typed in... */}
            <Chats key={props.space.id} path={path} />
            <SetupList />
            <Dock path={path} />
        </nav>
    );
}

/** The nanos and groups of a space and the artifacts someone pinned, and a field to find one once there are many. */
function Chats({ path }: { path: string }) {
    const { crew, groups, archived, pinnedPages: pages } = usePage<SharedProps>().props;
    const [query, setQuery] = useState('');
    const [problem, setProblem] = useState<string>();
    const isSearching = query.trim() !== '';
    const found = listCrew({ crew, groups, pages, archived }, query);
    // What a search finds has an order of its own...
    const pinned = isSearching ? [] : found.chats.filter((chat) => pinnedOf(chat) !== null);
    /** The row whose menu is open on a touch screen. */
    const [chosen, setChosen] = useState<string>();
    const isTouch = useTouch();
    const { list, dragged, grab, lineAt } = useListDrag<HTMLUListElement>(
        (path, after) => movePin(path, after, setProblem),
        setChosen,
    );
    const ground = useGlider(list);
    const clear = () => setQuery('');

    function press(event: KeyboardEvent) {
        // Enter also ends a word in Japanese or Chinese...
        if (event.nativeEvent.isComposing) {
            return;
        }

        if (event.key === 'Escape') {
            clear();
        }

        const [chat] = found.chats;
        const first = chat ? addressOf(chat) : found.archived.map(({ id }) => `/nanos/${id}`)[0];

        if (event.key === 'Enter' && isSearching) {
            router.visit(first ?? searchFor(query), { onStart: clear });
        }
    }

    return (
        <>
            {(isSearching || hasMany({ crew, groups, pages, archived })) && (
                <div className="relative mx-2 mb-2 shrink-0 max-md:mx-5 max-md:mb-3">
                    <SearchIcon
                        aria-hidden="true"
                        className="pointer-events-none absolute top-1/2 left-3 size-4 max-md:left-3.5 max-md:size-4.5 -translate-y-1/2 text-muted-foreground"
                    />
                    <Input
                        type="search"
                        aria-label="Search nanos, groups and pinned artifacts"
                        placeholder="Search"
                        autoComplete="off"
                        className="border-transparent bg-sidebar-accent/60 pl-9 max-md:h-11 max-md:rounded-xl max-md:pl-10.5 max-md:text-body-lg dark:bg-sidebar-accent/60"
                        value={query}
                        onChange={(event) => setQuery(event.target.value)}
                        onKeyDown={press}
                    />
                </div>
            )}
            {problem && (
                <div className="mx-2 mb-2 shrink-0 px-3 max-md:mx-5 max-md:px-0">
                    <Problem text={problem} />
                </div>
            )}
            <ul
                ref={list}
                className="relative isolate min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-2 max-md:space-y-0 max-md:pb-6 overscroll-contain"
            >
                <li
                    ref={ground}
                    role="presentation"
                    className="glider absolute inset-x-2 top-0 -z-10 rounded-xl bg-sidebar-accent opacity-0"
                />
                {found.chats.map((chat, index) => (
                    <li
                        key={chat.path}
                        data-id={index < pinned.length ? chat.path : undefined}
                        className={cn('relative', lineAt(index, pinned.length), {
                            'mb-3 max-md:mb-2': index === pinned.length - 1,
                            'opacity-50': chat.path === dragged,
                        })}
                    >
                        <SwipeRow
                            actions={(close) => (
                                <Actions chat={chat} close={close} say={setProblem} />
                            )}
                        >
                            <Row
                                chat={chat}
                                selected={path === chat.path}
                                onOpen={clear}
                                onGrab={(event) => {
                                    if (pinned.length > 1 && index < pinned.length) {
                                        grab(event, chat.path);
                                    } else {
                                        rest(event, () => setChosen(chat.path));
                                    }
                                }}
                            />
                            {isTouch ? (
                                <RowMenu
                                    chat={chat}
                                    pinned={pinned.map((other) => other.path)}
                                    isOpen={chosen === chat.path}
                                    onChange={(opens) => setChosen(opens ? chat.path : undefined)}
                                    onProblem={setProblem}
                                />
                            ) : (
                                <PinButton
                                    chat={chat}
                                    pinned={pinned.map((other) => other.path)}
                                    onProblem={setProblem}
                                />
                            )}
                        </SwipeRow>
                        {/* A search is for nanos and groups... */}
                        {chat.kind === 'nano' && !isSearching && (
                            <SideChats nano={chat.nano} path={path} onOpen={clear} />
                        )}
                    </li>
                ))}
                {/* Only a search finds what's set aside. All of it is in the menu of the space... */}
                {isSearching &&
                    found.archived.map((nano) => (
                        <li key={nano.id}>
                            <RowLink
                                href={`/nanos/${nano.id}`}
                                selected={path === `/nanos/${nano.id}`}
                                pinned={false}
                                unread={false}
                                onOpen={clear}
                                face={<Face nano={nano} className="size-10 max-md:size-13" />}
                                name={nano.name}
                                at={null}
                                status="ready"
                                preview="Archived"
                            />
                        </li>
                    ))}
                {crew.length === 0 && !isSearching && (
                    <li className="px-3 py-2 text-body text-muted-foreground">
                        {archived.length > 0
                            ? 'All nanos here are archived. Press the name of the space to see them.'
                            : 'No nanos yet.'}
                    </li>
                )}
                {isSearching && found.chats.length + found.archived.length === 0 && (
                    <li className="px-3 py-2 text-body text-muted-foreground">
                        <span role="status">
                            No nano, group or artifact you pinned has that name or role.
                        </span>
                    </li>
                )}
                {isSearching && (
                    <li>
                        <Link
                            href={searchFor(query)}
                            onClick={clear}
                            className="flex min-h-10 items-center gap-3 rounded-xl px-3 py-2 text-body outline-none hover:bg-sidebar-accent/60 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                        >
                            <TextSearchIcon
                                aria-hidden="true"
                                className="size-4 shrink-0 text-muted-foreground"
                            />
                            <span className="min-w-0 truncate">
                                Find “{query.trim()}” in all chats
                            </span>
                        </Link>
                    </li>
                )}
            </ul>
        </>
    );
}

type Say = (problem?: string) => void;

/** What a pin changes, and comes back as. */
const PINNED = ['crew', 'groups', 'pinnedPages'];

/** The same from the props that Inertia hands on without their types. */
function change(
    props: Record<string, unknown>,
    to: (rows: Omit<Crew, 'archived'>) => Omit<Crew, 'archived'>,
) {
    const { pages, ...others } = to({
        crew: props.crew as Crew['crew'],
        groups: props.groups as Crew['groups'],
        pages: props.pinnedPages as Crew['pages'],
    });

    return { ...others, pinnedPages: pages };
}

function togglePin(chat: Listed, onProblem: Say) {
    const isPinned = pinnedOf(chat) !== null;

    onProblem(undefined);
    inTurn((done) =>
        router.visit(`${chat.path}/pin`, {
            ...inBackground,
            method: isPinned ? 'delete' : 'post',
            only: PINNED,
            optimistic: (props) => change(props, (rows) => withPin(rows, chat, !isPinned)),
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
            only: PINNED,
            optimistic: (props) => change(props, (rows) => withPlace(rows, path, after)),
            ...orSay(onProblem),
            onFinish: done,
        }),
    );
}

const pinButton =
    'absolute right-1 bottom-1 grid size-7 place-items-center rounded-lg text-muted-foreground outline-none hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring';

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
                className={cn(pinButton, !isPinned && 'opacity-0 group-hover/row:opacity-100')}
                onClick={() => togglePin(chat, onProblem)}
            >
                <PinIcon className={cn('size-3.5', isPinned && 'fill-current')} />
            </button>
        );
    }

    return (
        <DropdownMenu>
            <DropdownMenuTrigger aria-label={`Move or unpin ${nameOf(chat)}`} className={pinButton}>
                <PinIcon className="size-3.5 fill-current" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-40">
                <PinItems chat={chat} pinned={pinned} onProblem={onProblem} />
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

/** What a pin can do in a menu. */
function PinItems({ chat, pinned, onProblem }: PinButtonProps) {
    const isPinned = pinnedOf(chat) !== null;
    const up = isPinned ? neighbour(pinned, chat.path, 'up') : undefined;
    const down = isPinned ? neighbour(pinned, chat.path, 'down') : undefined;

    return (
        <>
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
                {isPinned ? <PinOffIcon /> : <PinIcon />} {isPinned ? 'Unpin' : 'Pin'}
            </DropdownMenuItem>
        </>
    );
}

interface RowMenuProps extends PinButtonProps {
    isOpen: boolean;
    onChange: (opens: boolean) => void;
}

/**
 * What can be done with a chat on a touch screen, for a finger that rests on its row. Its button is the pin
 * of what's pinned. On the others only a screen reader or a keyboard finds it.
 */
function RowMenu({ chat, pinned, isOpen, onChange, onProblem }: RowMenuProps) {
    const isPinned = pinnedOf(chat) !== null;

    return (
        <DropdownMenu open={isOpen} onOpenChange={onChange}>
            <DropdownMenuTrigger
                aria-label={`Options for ${nameOf(chat)}`}
                className={cn(
                    'absolute right-0 bottom-0 grid size-10 place-items-center rounded-lg text-muted-foreground outline-none focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring max-md:bottom-1',
                    !isPinned && 'pointer-events-none opacity-0',
                )}
            >
                <PinIcon className="size-3.5 fill-current" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-52">
                <p className="truncate px-2 py-1.5 text-body-sm text-muted-foreground max-md:px-4">
                    {nameOf(chat)}
                </p>
                <PinItems chat={chat} pinned={pinned} onProblem={onProblem} />
                {chat.kind === 'nano' && (
                    <DropdownMenuItem
                        disabled={chat.nano.status === 'working'}
                        onClick={() => setAside(chat.nano, onProblem)}
                    >
                        <ArchiveIcon /> Archive
                    </DropdownMenuItem>
                )}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

/** What's behind a row that a finger pulled to the side. The menu has the same for everyone else. */
function Actions({ chat, close, say }: { chat: Listed; close: () => void; say: Say }) {
    const isPinned = pinnedOf(chat) !== null;

    return (
        <>
            <button
                type="button"
                className={cn(rowAction, 'bg-secondary text-secondary-foreground')}
                onClick={() => {
                    close();
                    togglePin(chat, say);
                }}
            >
                {isPinned ? <PinOffIcon /> : <PinIcon />}
                {isPinned ? 'Unpin' : 'Pin'}
            </button>
            {chat.kind === 'nano' && (
                <button
                    type="button"
                    disabled={chat.nano.status === 'working'}
                    className={cn(
                        rowAction,
                        'bg-primary text-primary-foreground disabled:bg-muted disabled:text-muted-foreground',
                    )}
                    onClick={() => {
                        close();
                        setAside(chat.nano, say);
                    }}
                >
                    <ArchiveIcon />
                    Archive
                </button>
            )}
        </>
    );
}

const rowAction =
    'flex w-21 flex-col items-center justify-center gap-1 text-label font-medium outline-none [&_svg]:size-5';

function setAside(nano: Member, onProblem: Say) {
    onProblem(undefined);
    archive(nano, () =>
        onProblem(`${nano.name} is working. Stop it first, or wait until it’s done.`),
    );
}

/** A finger that rests on a row which can't be moved. */
function rest(event: PointerEvent, onRest: () => void) {
    if (event.pointerType === 'mouse' || !event.isPrimary) {
        return;
    }

    const nothing = () => undefined;

    followPointer(
        event.nativeEvent,
        event.currentTarget,
        { onStart: onRest, onMove: nothing, onEnd: nothing },
        450,
    );
}

/** How far down a row is in the list, also one that's within another. */
function topIn(list: HTMLElement | null, row: HTMLElement): number {
    let top = 0;

    for (
        let at: Element | null = row;
        at instanceof HTMLElement && at !== list;
        at = at.offsetParent
    ) {
        top += at.offsetTop;
    }

    return top;
}

/**
 * The ground under the row that's open. It glides to the next one, so the eye can follow. Only what
 * draws the rows can use it: a component of its own isn't drawn again when they just change places.
 */
function useGlider(list: RefObject<HTMLUListElement | null>): RefObject<HTMLLIElement | null> {
    const ground = useRef<HTMLLIElement>(null);

    function place() {
        // The entry of a nano holds its other chats too, and only its own row is open...
        const open = list.current?.querySelector('[aria-current=page]');
        const row = open?.closest<HTMLElement>('.swipe-row, li');
        const glider = ground.current;

        if (!glider) {
            return;
        }

        if (row) {
            const wasHidden = glider.style.opacity !== '1';

            // It only glides from one row to another, and is there at once when the app opens...
            glider.style.transition = wasHidden ? 'none' : '';
            glider.style.translate = `0 ${topIn(list.current, row)}px`;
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

    // On every render, because a message or a new nano can move the rows too...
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

    return ground;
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
    /** Picks it up, or opens its menu. */
    onGrab: (event: PointerEvent) => void;
}

function Row({ chat, selected, onOpen, onGrab }: RowProps) {
    if (chat.kind === 'group') {
        const { group } = chat;

        return (
            <RowLink
                href={chat.path}
                selected={selected}
                pinned={group.pinned !== null}
                unread={group.unread}
                onOpen={onOpen}
                onGrab={onGrab}
                face={
                    <GroupFace
                        members={group.members}
                        className="size-10 max-md:size-13"
                        busy={group.working}
                    />
                }
                name={group.name}
                at={group.at}
                status={group.status}
                preview={group.preview || group.members.map(({ name }) => name).join(', ')}
            />
        );
    }

    if (chat.kind === 'page') {
        return (
            <RowLink
                href={addressOf(chat)}
                selected={selected}
                pinned
                unread={false}
                onOpen={onOpen}
                onGrab={onGrab}
                face={<AppIcon icon={chat.page.icon} className="size-10 max-md:size-13" />}
                name={nameOf(chat)}
                at={null}
                status="ready"
                preview={`${KINDS[chat.page.kind]} by ${chat.page.nano}`}
            />
        );
    }

    const { nano } = chat;

    return (
        <RowLink
            href={chat.path}
            selected={selected}
            pinned={nano.pinned !== null}
            unread={nano.unread}
            onOpen={onOpen}
            onGrab={onGrab}
            face={
                <Face
                    nano={nano}
                    className="size-10 max-md:size-13"
                    busy={nano.status === 'working'}
                />
            }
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
    unread: boolean;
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
    // They look at what's open, and the server may not know yet...
    const isUnread = props.unread && !selected;

    return (
        <Link
            href={href}
            onStart={onOpen}
            aria-current={selected ? 'page' : undefined}
            // The browser would drag its address instead...
            draggable={false}
            onPointerDown={onGrab}
            className="flex touch-pan-y items-center gap-3 rounded-xl px-2.5 py-2 outline-none select-none [-webkit-touch-callout:none] not-aria-[current=page]:hover:bg-sidebar-accent/60 focus-visible:ring-2 focus-visible:ring-ring max-md:h-18 max-md:gap-3.5 max-md:px-3"
        >
            {face}
            <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-2">
                    <span
                        className={cn(
                            'min-w-0 flex-1 truncate text-body font-medium max-md:text-body-lg max-md:leading-6 max-md:font-semibold',
                            isUnread && 'font-semibold max-md:font-bold',
                        )}
                    >
                        {name}
                    </span>
                    {at && (
                        <time
                            dateTime={at}
                            className={cn(
                                'shrink-0 text-label text-muted-foreground',
                                isUnread && 'font-medium text-foreground',
                            )}
                        >
                            {shortTime(at)}
                        </time>
                    )}
                </span>
                <span
                    className={cn(
                        'flex items-center gap-2 text-body-sm text-muted-foreground max-md:text-body',
                        {
                            'font-medium text-foreground': isUnread,
                            // Room for the pin...
                            'pr-6': pinned,
                            'group-hover/row:pr-6 group-has-[button:focus-visible]/row:pr-6':
                                !pinned,
                            'text-status-working': status === 'working',
                            'text-warning': status === 'waiting' || status === 'takeover',
                        },
                    )}
                >
                    <span className="min-w-0 flex-1 truncate">{activity[status] || preview}</span>
                    {isUnread && (
                        <span className="size-2.5 shrink-0 rounded-full bg-primary max-md:size-3">
                            <span className="sr-only">Unread</span>
                        </span>
                    )}
                </span>
            </span>
        </Link>
    );
}
