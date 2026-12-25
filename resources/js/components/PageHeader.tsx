import { Link } from '@inertiajs/react';
import { ChevronLeftIcon } from 'lucide-react';
import type { ReactNode } from 'react';

import { buttonVariants } from '@/components/ui/button-variants';
import { cn } from '@/lib/utils';

interface Props {
    children: ReactNode;
    back?: { href: string; label: string };
}

const CREW = { href: '/', label: 'Back to your crew' };

/** The bar at the top of a page. On a phone it has a way back, which is to the sidebar if nothing is closer. */
export default function PageHeader({ children, back = CREW }: Props) {
    return (
        <header className="app-bar @container/header flex shrink-0 items-center gap-3 border-b px-4">
            <Link
                href={back.href}
                aria-label={back.label}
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
