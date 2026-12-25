import Face from '@/components/Face';
import type { Face as Nano } from '@/lib/types';
import { cn } from '@/lib/utils';

/** Who a message in a group goes to. Nothing, when that's everyone. */
export default function SentTo({ faces, className }: { faces: Nano[]; className?: string }) {
    return (
        faces.length > 0 && (
            <p
                data-from="note"
                className={cn(
                    'flex flex-wrap items-center justify-end gap-x-2 text-label text-muted-foreground',
                    className,
                )}
            >
                To
                {faces.map((face) => (
                    <span key={face.id} className="flex min-w-0 items-center gap-1">
                        <Face nano={face} className="size-4" />
                        <span className="truncate">{face.name}</span>
                    </span>
                ))}
            </p>
        )
    );
}
