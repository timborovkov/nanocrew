import Face from '@/components/Face';
import type { Face as Nano } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    /** Missing once the nano is deleted. */
    face?: Nano;
    name: string;
    busy?: boolean;
    /** Whether the face stands beside what it says, where there's room. */
    beside?: boolean;
}

/** Whose words these are, where more than one nano can say something. */
export default function Speaker({ face, name, busy, beside }: Props) {
    return (
        <>
            {face && (
                <Face
                    nano={face}
                    className={cn(
                        'size-6',
                        beside && 'sm:absolute sm:top-0 sm:right-full sm:mr-4 sm:size-10',
                    )}
                    busy={busy}
                    lively
                />
            )}
            <span className={cn('min-w-0 truncate', busy && 'shimmer')}>{name}</span>
        </>
    );
}
