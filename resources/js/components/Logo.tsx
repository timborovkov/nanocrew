import { LIGHT, MARK, WORD } from '@/lib/logo';
import { cn } from '@/lib/utils';

/** The mark alone. Its edges are sharp at 16 pixels and multiples of that. */
export function Mark({ className = 'size-4', label }: { className?: string; label?: string }) {
    return (
        <svg
            viewBox="0 0 160 160"
            role={label ? 'img' : undefined}
            aria-label={label}
            aria-hidden={label ? undefined : true}
            className={cn('shrink-0 fill-foreground', className)}
        >
            <path d={MARK} />
        </svg>
    );
}

const [BIG, SMALL] = MARK.split(/(?<=z)(?=M)/);

/** The mark beside the name, with the light on: in the doorway, and in the dark in the small n. For where Nanocrew speaks for itself. */
export default function Logo({ className = 'h-8' }: { className?: string }) {
    return (
        <svg
            viewBox="0 0 822 160"
            role="img"
            aria-label="Nanocrew"
            className={cn('aspect-[822/160] shrink-0', className)}
        >
            <path d={LIGHT} className="fill-logo-doorway" />
            <path d={BIG} className="fill-foreground" />
            <path d={SMALL} className="fill-logo-nano" />
            <path d={WORD} transform="translate(205 30)" className="fill-foreground" />
        </svg>
    );
}
