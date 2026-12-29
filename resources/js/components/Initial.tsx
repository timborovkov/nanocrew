import { cn } from '@/lib/utils';

/** Stands for a person where a nano has its face. */
export default function Initial({
    name,
    className = 'size-5',
}: {
    name: string;
    className?: string;
}) {
    // One letter, also when it takes more than one code unit...
    const [initial = ''] = name.trim().toLocaleUpperCase();

    return (
        <span
            aria-hidden="true"
            className={cn(
                'flex shrink-0 items-center justify-center rounded-full bg-primary text-label font-medium text-primary-foreground',
                className,
            )}
        >
            {initial}
        </span>
    );
}
