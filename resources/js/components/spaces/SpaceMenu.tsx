import { Link, router, usePage } from '@inertiajs/react';
import { ArchiveIcon, CheckIcon, ChevronsUpDownIcon, PlusIcon, UsersIcon } from 'lucide-react';
import { useState } from 'react';

import ArchivedNanos from '@/components/spaces/ArchivedNanos';
import NewSpace from '@/components/spaces/NewSpace';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { SharedProps } from '@/lib/types';

/** Which space the sidebar shows, what's set aside in it, and the way to another one. */
export default function SpaceMenu() {
    const { space, spaces, archived } = usePage<SharedProps>().props;
    const [creating, setCreating] = useState(false);
    const [showsArchived, setShowsArchived] = useState(false);

    return (
        <>
            <DropdownMenu>
                <DropdownMenuTrigger
                    aria-label={`Space: ${space.name}`}
                    className="flex min-w-0 items-center gap-2 rounded-lg px-2 py-1.5 text-left outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring max-md:order-first max-md:-ml-2 max-md:text-title max-md:font-bold md:w-full md:text-body-sm md:text-muted-foreground pointer-coarse:min-h-10"
                >
                    <span className="min-w-0 truncate md:flex-1">{space.name}</span>
                    <ChevronsUpDownIcon className="size-3.5 shrink-0 text-muted-foreground max-md:size-5" />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="start" className="max-w-72">
                    {spaces.map(({ id, name }) => (
                        <DropdownMenuItem
                            key={id}
                            aria-current={id === space.id ? 'true' : undefined}
                            onClick={() => id !== space.id && router.post(`/spaces/${id}/open`)}
                        >
                            <span className="min-w-0 flex-1 truncate">{name}</span>
                            {id === space.id && <CheckIcon />}
                        </DropdownMenuItem>
                    ))}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem render={<Link href="/settings/space" />}>
                        <UsersIcon />
                        People and invites
                    </DropdownMenuItem>
                    {archived.length > 0 && (
                        <DropdownMenuItem onClick={() => setShowsArchived(true)}>
                            <ArchiveIcon />
                            <span className="flex-1">Archived nanos</span>
                            <span className="text-muted-foreground tabular-nums">
                                {archived.length}
                            </span>
                        </DropdownMenuItem>
                    )}
                    <DropdownMenuItem onClick={() => setCreating(true)}>
                        <PlusIcon />
                        New space
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>
            <ArchivedNanos open={showsArchived} onOpenChange={setShowsArchived} />
            <NewSpace open={creating} onOpenChange={setCreating} />
        </>
    );
}
