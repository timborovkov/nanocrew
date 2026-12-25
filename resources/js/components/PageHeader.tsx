import { Link } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import { buttonVariants } from '@/components/ui/button-variants';
import { cn } from '@/lib/utils';

/** The bar at the top of a page, with a way back to the sidebar on a phone. */
export default function PageHeader({ children }: { children: ReactNode }) {
    return (
        <header className="app-bar @container/header flex shrink-0 items-center gap-3 border-b px-4">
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
