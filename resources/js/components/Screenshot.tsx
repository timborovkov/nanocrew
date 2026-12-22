import { useState } from 'react';

import { cn } from '@/lib/utils';

interface Props {
    nanoId: number;
    id: number;
    className?: string;
}

/** A page a nano had open. Only the newest ones are kept. */
export default function Screenshot({ nanoId, id, className }: Props) {
    const [gone, setGone] = useState(false);

    if (gone) {
        return (
            <p className="border-t px-4 py-3 text-muted-foreground">
                This screenshot isn’t kept any more.
            </p>
        );
    }

    return (
        <img
            src={`/nanos/${nanoId}/screenshots/${id}`}
            alt="The page in the nano’s browser"
            className={cn('aspect-video w-full object-contain', className)}
            onError={() => setGone(true)}
        />
    );
}
