import Face from '@/components/Face';
import GroupFace from '@/components/groups/GroupFace';
import { Back } from '@/components/PageHeader';
import { ShowSidebar } from '@/components/SidebarButton';
import { Spinner } from '@/components/ui/spinner';
import type { ListedGroup, Look } from '@/lib/types';
import { isOverList } from '@/lib/screens';
import { cn } from '@/lib/utils';

interface Props {
    path: string;
    /** The nano or group whose page it is. What's known of it is already there. */
    nano?: Look & { id: number; name: string };
    group?: ListedGroup;
}

/** What's sure about a page that's still loading. What isn't is left empty, or it would jump once it's there. */
export default function Loading({ path, nano, group }: Props) {
    const isChat = /^\/(nanos|groups|chats)\/\d+$/.test(path);
    const name = nano?.name ?? group?.name;

    return (
        <div className="flex h-full flex-col bg-background">
            <div
                className={cn(
                    'app-bar flex shrink-0 items-center gap-2 px-4 max-md:px-5',
                    !isChat && 'border-b',
                )}
            >
                {isOverList(path) && <Back className="mr-1 md:hidden" />}
                <ShowSidebar className="-ml-2" />
                {nano && <Face nano={nano} className="size-8" />}
                {group && <GroupFace members={group.members} className="size-8" />}
                {name && <span className="truncate text-body font-medium">{name}</span>}
            </div>
            <LateSpinner className="min-h-0 flex-1" />
            {isChat && (
                <div className="chat-column pb-3 md:pb-4">
                    <div className="chat-box h-26 max-md:h-13.5 pointer-coarse:h-27 pointer-coarse:max-md:h-14.5" />
                </div>
            )}
        </div>
    );
}

/** Only shows once it takes so long that people wonder. */
export function LateSpinner({ className }: { className?: string }) {
    return (
        <div className={cn('late grid place-items-center', className)}>
            <Spinner className="size-5 text-muted-foreground" />
        </div>
    );
}
