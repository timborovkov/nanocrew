import { Link, router, usePage } from '@inertiajs/react';
import { CheckIcon, ChevronsUpDownIcon, PlusIcon, UsersIcon } from 'lucide-react';
import { useState } from 'react';

import NewSpace from '@/components/spaces/NewSpace';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import type { SharedProps } from '@/lib/types';

/** Which space the sidebar shows, and the way to another one. */
export default function SpaceMenu() {
    const { space, spaces } = usePage<SharedProps>().props;
    const [creating, setCreating] = useState(false);

    return (
        <>
            <DropdownMenu>
                <DropdownMenuTrigger
                    aria-label={`Space: ${space.name}`}
                    className="flex min-w-0 items-center gap-2 rounded-lg px-2 py-1.5 text-left outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring max-md:-mx-2 max-md:max-w-[calc(100%+1rem)] max-md:text-title max-md:font-bold md:w-full md:text-body-sm md:text-muted-foreground pointer-coarse:min-h-10"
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
                    <DropdownMenuItem onClick={() => setCreating(true)}>
                        <PlusIcon />
                        New space
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>
            <NewSpace open={creating} onOpenChange={setCreating} />
        </>
    );
}
