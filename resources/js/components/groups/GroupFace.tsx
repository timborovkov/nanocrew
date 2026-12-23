import { UsersIcon } from 'lucide-react';

import Glyph from '@/components/Glyph';
import type { Face } from '@/lib/types';
import { cn } from '@/lib/utils';

const TILES = 4;

interface Props {
    members: Face[];
    className?: string;
    busy?: boolean;
}

/** A small tile for each member, two by two. When they don't all fit, the last one counts the rest. */
export default function GroupFace({ members, className = 'size-8', busy }: Props) {
    if (members.length === 0) {
        return <UsersIcon aria-hidden="true" className={cn('text-muted-foreground', className)} />;
    }

    const shown = members.slice(0, members.length > TILES ? TILES - 1 : TILES);
    const rest = members.length - shown.length;

    return (
        <span
            aria-hidden="true"
            className={cn(
                'grid shrink-0 place-items-center gap-[8%]',
                members.length > 1 && 'grid-cols-2',
                members.length > 2 && 'grid-rows-2',
                className,
            )}
        >
            {shown.map(({ id, glyph, color }) => (
                <Glyph
                    key={id}
                    seed={glyph}
                    color={color}
                    className="size-full min-h-0"
                    busy={busy}
                />
            ))}
            {rest > 0 && <span className="text-label leading-none font-medium">{rest}</span>}
        </span>
    );
}
