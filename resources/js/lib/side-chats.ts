import type { Archived, Member, OpenedSideChat, SideChat } from '@/lib/types';

/** How many of someone's own chats are always in sight under a nano. */
const IN_SIGHT = 3;

/** After how long without a message a chat folds away. */
const OLD = 7 * 24 * 60 * 60 * 1000;

/** What to call one before anyone wrote there. */
export function titleOf({ title }: Pick<SideChat, 'title'>): string {
    return title || 'New chat';
}

/** What the page of a chat is called. */
export function pageTitle(nano: { name: string }, chat: OpenedSideChat | null): string {
    return chat ? `${titleOf(chat)} · ${nano.name}` : nano.name;
}

/** The address of a nano's main chat, or of another one with it. */
export function chatPath(nano: { id: number }, chat?: Pick<OpenedSideChat, 'id'> | null): string {
    return chat ? `/chats/${chat.id}` : `/nanos/${nano.id}`;
}

export function isSideChat(path: string): boolean {
    return /^\/chats\/\d+$/.test(path);
}

/** The nano someone talks to at an address, as far as the lists know it. */
export function nanoAt(
    path: string,
    { crew, archived }: { crew: Member[]; archived: Archived[] },
): Member | Archived | undefined {
    return (
        [...crew, ...archived].find((nano) => path === chatPath(nano)) ??
        crew.find((nano) => nano.chats.some((chat) => path === chatPath(nano, chat)))
    );
}

/**
 * A nano's other chats as the sidebar has them: those in sight, and the rest, which are folded. In sight are
 * the last ones someone used themselves, and any that has something for them or is open. An empty one is only there
 * while it's open.
 */
export function foldChats(
    chats: SideChat[],
    path: string,
    now = Date.now(),
): { shown: SideChat[]; folded: SideChat[] } {
    const isOpen = ({ id }: SideChat) => path === `/chats/${id}`;
    const known = chats.filter((chat) => chat.used_at !== null || isOpen(chat));
    const recent = new Set(
        known
            .filter(({ is_own, used_at }) => is_own && now - Date.parse(used_at ?? '') < OLD)
            .slice(0, IN_SIGHT),
    );
    const isShown = (chat: SideChat) =>
        recent.has(chat) ||
        isOpen(chat) ||
        chat.unread ||
        chat.status === 'waiting' ||
        chat.status === 'takeover';

    return {
        shown: known.filter(isShown),
        folded: known.filter((chat) => !isShown(chat)),
    };
}
