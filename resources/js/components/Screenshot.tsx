import { useState } from 'react';

import type { Seen } from '@/lib/tools';
import { cn } from '@/lib/utils';

interface Props extends Partial<Pick<Seen, 'points'>> {
    nanoId: number;
    id: number;
    className?: string;
}

/** What a nano saw on one of its screens. Only the newest ones are kept. */
export default function Screenshot({ nanoId, id, points = [], className }: Props) {
    const [gone, setGone] = useState(false);
    const [size, setSize] = useState<{ width: number; height: number }>();

    if (gone) {
        return (
            <p className="px-3 py-2 text-muted-foreground">This screenshot isn’t kept any more.</p>
        );
    }

    const picture = (
        <img
            src={`/nanos/${nanoId}/screenshots/${id}`}
            alt="What the nano saw on its screen"
            className={
                points.length > 0
                    ? cn('w-full', className, 'max-h-none')
                    : cn('aspect-video w-full object-contain', className)
            }
            onLoad={({ currentTarget }) =>
                setSize({
                    width: currentTarget.naturalWidth,
                    height: currentTarget.naturalHeight,
                })
            }
            onError={() => setGone(true)}
        />
    );

    if (points.length === 0) {
        return picture;
    }

    return (
        <div className="relative">
            {picture}
            {size &&
                points.map(([x, y], index) => (
                    <span
                        key={index === 0 ? 'from' : 'to'}
                        title={points.length > 1 ? (index === 0 ? 'From here' : 'To here') : 'Here'}
                        className={cn(
                            'pointer-events-none absolute size-5 -translate-1/2 rounded-full border-2 border-white ring-2 ring-black',
                            index > 0 && 'bg-black/60',
                        )}
                        style={{
                            left: `${(100 * x) / size.width}%`,
                            top: `${(100 * y) / size.height}%`,
                        }}
                    />
                ))}
        </div>
    );
}
