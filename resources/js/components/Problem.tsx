import { cn } from '@/lib/utils';

/** Why something didn't work, read out as soon as it shows. */
export default function Problem({ text, className }: { text?: string; className?: string }) {
    return (
        text && (
            <p
                role="alert"
                className={cn('text-body-sm wrap-anywhere text-destructive', className)}
            >
                {text}
            </p>
        )
    );
}
