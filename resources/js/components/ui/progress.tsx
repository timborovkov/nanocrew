// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { Progress as ProgressPrimitive } from '@base-ui/react/progress';
import { stateClassName } from '@/lib/utils';

function Progress({ className, children, value, ...props }: ProgressPrimitive.Root.Props) {
    return (
        <ProgressPrimitive.Root
            value={value}
            data-slot="progress"
            className={stateClassName('flex flex-wrap gap-3', className)}
            {...props}
        >
            {children}
            <ProgressTrack>
                <ProgressIndicator />
            </ProgressTrack>
        </ProgressPrimitive.Root>
    );
}

function ProgressTrack({ className, ...props }: ProgressPrimitive.Track.Props) {
    return (
        <ProgressPrimitive.Track
            className={stateClassName(
                'relative flex h-1 w-full items-center overflow-x-hidden rounded-full bg-muted',
                className,
            )}
            data-slot="progress-track"
            {...props}
        />
    );
}

function ProgressIndicator({ className, ...props }: ProgressPrimitive.Indicator.Props) {
    return (
        <ProgressPrimitive.Indicator
            data-slot="progress-indicator"
            className={stateClassName('h-full bg-primary transition-all', className)}
            {...props}
        />
    );
}

export { Progress };
