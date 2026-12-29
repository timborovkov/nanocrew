import { Link, usePage } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';
import { use } from 'react';
import type { ReactNode } from 'react';

import { ShowSidebar } from '@/components/SidebarButton';
import { buttonVariants } from '@/components/ui/button-variants';
import { tabOf } from '@/lib/screens';
import { WayBack } from '@/lib/use-stack';
import { cn } from '@/lib/utils';

interface Props {
    children: ReactNode;
    back?: { href: string; label: string };
    /** How wide the screen has to be for what it leads back to to be beside the page. */
    backBelow?: 'md' | 'lg';
    /** Without a line under it, where what scrolls below fades out by itself. */
    plain?: boolean;
}

const CREW = { href: '/', label: 'Back to your crew' };

/**
 * The bar at the top of a page. On a phone it has a way back, which is to the sidebar if nothing is closer.
 * Only the places in the bar at the bottom have none.
 */
export default function PageHeader({ children, back = CREW, backBelow = 'md', plain }: Props) {
    const here = usePage().url.split('?')[0] ?? '';

    return (
        <header
            className={cn(
                'app-bar @container/header flex shrink-0 items-center gap-3 px-4 max-md:px-5',
                !plain && 'border-b',
            )}
        >
            {(back !== CREW || !tabOf(here)) && (
                <Back {...back} className={backBelow === 'lg' ? 'lg:hidden' : 'md:hidden'} />
            )}
            <ShowSidebar className={cn('-ml-2', backBelow === 'lg' && 'max-lg:ml-0')} />
            {children}
        </header>
    );
}

interface BackProps {
    href?: string;
    label?: string;
    className?: string;
}

/** To the list it slides away at once, and elsewhere it's a link. */
export function Back({ href = CREW.href, label = CREW.label, className }: BackProps) {
    const leave = use(WayBack);

    return (
        <Link
            href={href}
            aria-label={label}
            className={cn(
                buttonVariants({ variant: 'ghost', size: 'icon' }),
                '-ml-2 max-md:-ml-3',
                className,
            )}
            onClick={(event) => {
                if (leave && href === CREW.href) {
                    event.preventDefault();
                    leave();
                }
            }}
        >
            <ChevronLeftIcon className="max-md:size-6" />
        </Link>
    );
}
