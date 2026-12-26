import { Link, router, usePage } from '@inertiajs/react';
import { ChevronsUpDownIcon, LogOutIcon, SettingsIcon } from 'lucide-react';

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
import { forgetVoiceChat } from '@/lib/voice-chat';

/** Who is logged in, with their settings and the way out. */
export default function AccountMenu() {
    const userName = usePage<SharedProps>().props.userName ?? '';
    // One letter, also when it takes more than one code unit...
    const [initial = ''] = userName.trim().toLocaleUpperCase();

    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                aria-label={`Account: ${userName}`}
                className="m-2 max-md:my-1 flex shrink-0 items-center gap-2 rounded-lg px-3 py-2 text-left outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-expanded:bg-sidebar-accent pointer-coarse:min-h-11"
            >
                <span
                    aria-hidden="true"
                    className="flex size-7 shrink-0 items-center justify-center rounded-full bg-primary text-label font-medium text-primary-foreground"
                >
                    {initial}
                </span>
                <span className="min-w-0 flex-1 truncate text-body">{userName}</span>
                <ChevronsUpDownIcon className="size-3.5 shrink-0 text-muted-foreground" />
            </DropdownMenuTrigger>
            <DropdownMenuContent side="top">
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
