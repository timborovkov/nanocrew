import { MODES } from '@/lib/approvals';
import type { ApprovalMode } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    mode: ApprovalMode;
    className?: string;
}

/** What a mode means exactly, folded away. Nothing for one whose line says it all. */
export default function ModeDetails({ mode, className }: Props) {
    const { more } = MODES[mode];

    if (!more) {
        return null;
    }

    return (
        <details className={cn('text-body-sm text-muted-foreground', className)}>
            <summary className="w-fit cursor-pointer rounded-sm outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.5">
                {more.title}
            </summary>
            <ul className="mt-2 list-disc space-y-1 pl-5">
                {more.points.map((point) => (
                    <li key={point}>{point}</li>
                ))}
            </ul>
        </details>
    );
}
