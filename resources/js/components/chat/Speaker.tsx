import Face from '@/components/Face';
import type { Face as Nano } from '@/lib/types';
import { cn } from '@/lib/utils';

interface Props {
    /** Missing once the nano is deleted. */
    face?: Nano;
    name: string;
    busy?: boolean;
}

/** Whose words these are, where more than one nano can say something. */
export default function Speaker({ face, name, busy }: Props) {
    return (
        <>
            {face && <Face nano={face} className="size-6" busy={busy} lively />}
            <span className={cn('min-w-0 truncate', busy && 'shimmer')}>{name}</span>
        </>
    );
}
