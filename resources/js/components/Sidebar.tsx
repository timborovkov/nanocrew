import { Link, usePage } from '@inertiajs/react';
import { LogOutIcon, PlusIcon, SettingsIcon } from 'lucide-react';

import Glyph from '@/components/Glyph';
import { buttonVariants } from '@/components/ui/button-variants';
import { shortTime } from '@/lib/time';
import type { Member, SharedProps } from '@/lib/types';
import { cn } from '@/lib/utils';

const iconLink = cn(buttonVariants({ variant: 'ghost', size: 'icon' }), 'text-muted-foreground');

export default function Sidebar({ className }: { className?: string }) {
    const { props, url } = usePage<SharedProps>();
    const path = url.split('?')[0];

    return (
        <nav
            aria-label="Your crew"
            className={cn(
                'flex min-h-0 flex-col border-r border-sidebar-border bg-sidebar',
                className,
            )}
        >
            <header className="flex items-center gap-1 px-3 pt-3 pb-2">
                <Link href="/" className="flex-1 truncate px-2 text-heading3 font-semibold">
                    {props.appName}
                </Link>
                <Link href="/nanos/new" aria-label="New nano" className={iconLink}>
                    <PlusIcon />
                </Link>
            </header>
            <ul className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-2">
                {props.crew.map((member) => (
                    <li key={member.id}>
                        <Row member={member} selected={path === `/nanos/${member.id}`} />
                    </li>
                ))}
                {props.crew.length === 0 && (
                    <li className="px-3 py-2 text-body text-muted-foreground">No nanos yet.</li>
                )}
            </ul>
            <footer className="flex items-center gap-1 px-3 py-2">
                <span className="min-w-0 flex-1 truncate px-2 text-body-sm text-muted-foreground">
                    {props.userName}
                </span>
                <Link href="/settings/appearance" aria-label="Settings" className={iconLink}>
                    <SettingsIcon />
                </Link>
                <Link
                    href="/logout"
                    method="post"
                    as="button"
                    aria-label="Log out"
                    className={iconLink}
                >
                    <LogOutIcon />
                </Link>
            </footer>
        </nav>
    );
}

const activity = {
    ready: '',
    working: 'Working',
    waiting: 'Needs your OK',
};

function Row({ member, selected }: { member: Member; selected: boolean }) {
    return (
        <Link
            href={`/nanos/${member.id}`}
            aria-current={selected ? 'page' : undefined}
            className="flex items-center gap-3 rounded-xl px-3 py-2.5 outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-sidebar-accent"
        >
            <Glyph seed={member.id} className="size-9" busy={member.status === 'working'} />
            <span className="min-w-0 flex-1">
                <span className="flex items-baseline gap-2">
                    <span className="min-w-0 flex-1 truncate text-body font-medium">
                        {member.name}
                    </span>
                    {member.at && (
                        <time
                            dateTime={member.at}
                            className="shrink-0 text-label text-muted-foreground"
                        >
                            {shortTime(member.at)}
                        </time>
                    )}
                </span>
                <span
                    className={cn('block truncate text-body-sm text-muted-foreground', {
                        'text-status-working': member.status === 'working',
                        'text-warning': member.status === 'waiting',
                    })}
                >
                    {activity[member.status] || member.preview || 'Say hello'}
                </span>
            </span>
        </Link>
    );
}
