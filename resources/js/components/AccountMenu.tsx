import { Link, router, usePage } from '@inertiajs/react';
import { LayoutGridIcon, LogOutIcon, SettingsIcon } from 'lucide-react';

import { dockItem } from '@/components/dock-variants';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { forgetDictation } from '@/lib/dictation';
import { forgetDrafts } from '@/lib/drafts';
import type { SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';
import { forgetVoiceChat } from '@/lib/voice-chat';

/** Who is logged in, with their apps, their settings and the way out. */
export default function AccountMenu() {
    const userName = usePage<SharedProps>().props.userName ?? '';
    // One letter, also when it takes more than one code unit...
    const [initial = ''] = userName.trim().toLocaleUpperCase();

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                aria-label={`Account: ${userName}`}
                className={cn(dockItem, 'w-full')}
            >
                <span
                    aria-hidden="true"
                    className="flex size-5 items-center justify-center rounded-full bg-primary text-label font-medium text-primary-foreground"
                >
                    {initial}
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

function logOut() {
    router.post(
        '/logout',
        {},
        {
            onSuccess: () => {
                forgetDrafts();
                forgetDictation();
                forgetVoiceChat();
            },
        },
    );
}
