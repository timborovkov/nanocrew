import { Progress as ProgressPrimitive } from '@base-ui/react/progress';

import { cn } from '@/lib/utils';

/** A bar that's full at 100. Give it an `aria-label`. */
function Progress({ className, ...props }: Omit<ProgressPrimitive.Root.Props, 'children'>) {
    return (
        <ProgressPrimitive.Root data-slot="progress" {...props}>
            <ProgressPrimitive.Track
                className={cn('h-1.5 overflow-hidden rounded-full bg-secondary', className)}
            >
                <ProgressPrimitive.Indicator className="rounded-full bg-primary transition-[width]" />
            </ProgressPrimitive.Track>
        </ProgressPrimitive.Root>
    );
}

export { Progress };
