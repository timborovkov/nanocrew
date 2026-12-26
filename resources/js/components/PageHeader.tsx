import { Link } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import { ShowSidebar } from '@/components/SidebarButton';
import { buttonVariants } from '@/components/ui/button-variants';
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

/** The bar at the top of a page. On a phone it has a way back, which is to the sidebar if nothing is closer. */
export default function PageHeader({ children, back = CREW, backBelow = 'md', plain }: Props) {
    return (
        <header
            className={cn(
                'app-bar @container/header flex shrink-0 items-center gap-3 px-4',
                !plain && 'border-b',
            )}
        >
            <Link
                href={back.href}
                aria-label={back.label}
                className={cn(
                    buttonVariants({ variant: 'ghost', size: 'icon' }),
                    '-ml-2',
                    backBelow === 'lg' ? 'lg:hidden' : 'md:hidden',
                )}
            >
                <ChevronLeftIcon />
            </Link>
            <ShowSidebar className={cn('-ml-2', backBelow === 'lg' && 'max-lg:ml-0')} />
            {children}
        </header>
    );
}
