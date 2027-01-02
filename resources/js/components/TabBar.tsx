import { Link, usePage } from '@inertiajs/react';
import { CircleCheckBigIcon, MessageCircleIcon, SquareKanbanIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import Initial from '@/components/Initial';
import NeedsYou from '@/components/NeedsYou';
import { tabOf } from '@/lib/screens';
import type { SharedProps } from '@/lib/types';

/** The four places of the app on a phone. They stay where they are, and only a chat covers them. */
export default function TabBar({ path }: { path: string }) {
    const { space, toApprove, toReplace = [], userName } = usePage<SharedProps>().props;
    const tab = tabOf(path);

    return (
        <nav
            aria-label="Places"
            className="app-under app-tabs grid grid-cols-4 border-t bg-background pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) md:hidden"
        >
            <Place href="/" label="Chats" isHere={tab === 'chats'}>
                <MessageCircleIcon className="size-6" />
            </Place>
            <Place href={`/spaces/${space.id}/tasks`} label="Tasks" isHere={tab === 'tasks'}>
                <SquareKanbanIcon className="size-6" />
            </Place>
            <Place href="/approvals" label="Approvals" isHere={tab === 'approvals'}>
                <CircleCheckBigIcon className="size-6" />
                {toApprove > 0 && (
                    <span className="absolute -top-1.5 left-3.5 min-w-5 rounded-full bg-primary px-1.5 text-center text-label font-semibold text-primary-foreground tabular-nums ring-2 ring-background">
                        {toApprove}
                        <span className="sr-only"> waiting for you</span>
                    </span>
                )}
            </Place>
            <Place href="/settings" label="You" isHere={tab === 'you'}>
                <Initial name={userName ?? ''} className="size-6" />
                {toReplace.length > 0 && (
                    <NeedsYou className="absolute -top-0.5 -right-0.5 size-2.5 ring-2 ring-background" />
                )}
            </Place>
        </nav>
    );
}

interface PlaceProps {
    href: string;
    label: string;
    isHere: boolean;
    children: ReactNode;
}

function Place({ href, label, isHere, children }: PlaceProps) {
    return (
        <Link
            href={href}
            aria-current={isHere ? 'page' : undefined}
            className="flex min-w-0 flex-col items-center justify-center gap-1 text-label text-muted-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset aria-[current=page]:font-medium aria-[current=page]:text-foreground"
        >
            <span className="relative">{children}</span>
            {label}
        </Link>
    );
}
