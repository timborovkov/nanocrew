import { Link } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import { buttonVariants } from '@/components/ui/button-variants';
import { cn } from '@/lib/utils';

interface Props {
    children: ReactNode;
    /** Without a line under it, where what scrolls below fades out by itself. */
    plain?: boolean;
}

/** The bar at the top of a page, with a way back to the sidebar on a phone. */
export default function PageHeader({ children, plain }: Props) {
    return (
        <header
            className={cn(
                'app-bar @container/header flex shrink-0 items-center gap-3 px-4',
                !plain && 'border-b',
            )}
        >
            <Link
                href="/"
                aria-label="Back to your crew"
                className={cn(
                    buttonVariants({ variant: 'ghost', size: 'icon' }),
                    '-ml-2 md:hidden',
                )}
            >
                <ChevronLeftIcon />
            </Link>
            {children}
        </header>
    );
}
