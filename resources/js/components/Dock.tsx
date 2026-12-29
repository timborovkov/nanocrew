import { Link, usePage } from '@inertiajs/react';
import { CircleCheckBigIcon, SquareKanbanIcon } from 'lucide-react';

import AccountMenu from '@/components/AccountMenu';
import { dockItem } from '@/components/dock-variants';
import type { SharedProps } from '@/lib/types';

/** Where else someone can go, in one row below their chats, with their account at its end. A phone has `TabBar`. */
export default function Dock({ path }: { path: string }) {
    const { space, toApprove } = usePage<SharedProps>().props;
    const tasks = `/spaces/${space.id}/tasks`;

    return (
        <ul className="grid shrink-0 grid-cols-3 gap-1 border-t p-2 max-md:hidden">
            <li>
                <Link
                    href={tasks}
                    aria-current={path === tasks ? 'page' : undefined}
                    className={dockItem}
                >
                    <SquareKanbanIcon className="size-5" />
                    Tasks
                </Link>
            </li>
            <li>
                <Link
                    href="/approvals"
                    aria-current={path === '/approvals' ? 'page' : undefined}
                    className={dockItem}
                >
                    <span className="relative">
                        <CircleCheckBigIcon className="size-5" />
                        {toApprove > 0 && (
                            <span className="absolute top-1/2 left-full ml-1 -translate-y-1/2 font-medium text-foreground tabular-nums">
                                {toApprove}
                                <span className="sr-only"> waiting for you</span>
                            </span>
                        )}
                    </span>
                    Approvals
                </Link>
            </li>
            <li>
                <AccountMenu />
            </li>
        </ul>
    );
}
