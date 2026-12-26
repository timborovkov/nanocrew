import { Link } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';

import { pageAt } from '@/lib/settings';
import { cn } from '@/lib/utils';

interface Props {
    href: string;
    label: string;
}

/** The way out of a settings page inside another. */
export default function BackTo({ href, label }: Props) {
    // On a narrow screen, the bar at the top leads back to a page of the list already...
    const isInBar = pageAt(href)?.isInside === false;

    return (
        <Link
            href={href}
            className={cn(
                'inline-flex max-w-full items-center gap-1 text-body-sm text-muted-foreground hover:text-foreground',
                isInBar && 'max-lg:hidden',
            )}
        >
            <ChevronLeftIcon className="size-4 shrink-0" />
            <span className="truncate">{label}</span>
        </Link>
    );
}
