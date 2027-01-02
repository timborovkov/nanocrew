import { cn } from '@/lib/utils';

/** A dot on what leads to a key or sign-in that has to be replaced. */
export default function NeedsYou({ className }: { className?: string }) {
    return (
        <span className={cn('size-2 shrink-0 rounded-full bg-destructive', className)}>
            <span className="sr-only"> needs you</span>
        </span>
    );
}
