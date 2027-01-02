import { Link, usePage } from '@inertiajs/react';
import { LayoutGridIcon, LogOutIcon, SettingsIcon } from 'lucide-react';

import { dockItem } from '@/components/dock-variants';
import Initial from '@/components/Initial';
import NeedsYou from '@/components/NeedsYou';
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
    const { userName: name, toReplace = [] } = usePage<SharedProps>().props;
    const userName = name ?? '';
    const needsThem = toReplace.length > 0;

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                aria-label={`Account: ${userName}${needsThem ? ', something needs you' : ''}`}
                className={cn(dockItem, 'w-full')}
            >
                <span className="relative">
                    <Initial name={userName} />
                    {needsThem && (
                        <NeedsYou className="absolute -top-0.5 -right-0.5 ring-2 ring-sidebar" />
                    )}
                </span>
                Account
            </DropdownMenuTrigger>
            <DropdownMenuContent side="top" align="end" className="min-w-52">
                <p className="truncate px-2 py-1.5 text-body-sm text-muted-foreground">
                    {userName}
                </p>
                <DropdownMenuItem render={<Link href="/settings/connections" />}>
                    <LayoutGridIcon />
                    Apps
                    {toReplace.includes('/settings/connections') && (
                        <NeedsYou className="ml-auto" />
                    )}
                </DropdownMenuItem>
                <DropdownMenuItem render={<Link href="/settings" />}>
                    <SettingsIcon />
                    Settings
                    {needsThem && <NeedsYou className="ml-auto" />}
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
