// From shadcn/ui (https://github.com/shadcn-ui/ui), MIT. Changed for Nanocrew.
import type { ComponentProps } from 'react';

import { cn } from '@/lib/utils';

function Skeleton({ className, ...props }: ComponentProps<'div'>) {
    return (
        <div
            data-slot="skeleton"
            // Still, because what blinks makes any wait feel longer...
            className={cn('late rounded-md bg-muted', className)}
            {...props}
        />
    );
}

export { Skeleton };
