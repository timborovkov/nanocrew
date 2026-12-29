import { Link, usePage } from '@inertiajs/react';
import { LayoutGridIcon, LogOutIcon, SettingsIcon } from 'lucide-react';

import { dockItem } from '@/components/dock-variants';
import Initial from '@/components/Initial';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { logOut } from '@/lib/log-out';
import type { SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

/** Who is logged in, with their apps, their settings and the way out. */
export default function AccountMenu() {
    const userName = usePage<SharedProps>().props.userName ?? '';

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                aria-label={`Account: ${userName}`}
                className={cn(dockItem, 'w-full')}
            >
                <Initial name={userName} />
                Account
            </DropdownMenuTrigger>
            <DropdownMenuContent side="top" align="end" className="min-w-52">
                <p className="truncate px-2 py-1.5 text-body-sm text-muted-foreground">
                    {userName}
                </p>
                <DropdownMenuItem render={<Link href="/settings/connections" />}>
                    <LayoutGridIcon />
                    Apps
                </DropdownMenuItem>
                <DropdownMenuItem render={<Link href="/settings" />}>
                    <SettingsIcon />
                    Settings
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem onClick={logOut}>
                    <LogOutIcon />
                    Log out
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
