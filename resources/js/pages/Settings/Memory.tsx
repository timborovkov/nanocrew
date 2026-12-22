import { Head } from '@inertiajs/react';

import MemoryList from '@/components/MemoryList';
import type { Memory } from '@/lib/types';

export default function SharedMemory({ memories }: { memories: Memory[] }) {
    return (
        <section aria-labelledby="shared-memory">
            <Head title="Memory" />
            <h2 id="shared-memory" className="mb-1 text-heading3 font-medium">
                Shared memory
            </h2>
            <p className="mb-5 text-body text-muted-foreground">
                All your nanos read this and can add to it.
            </p>
            <MemoryList memories={memories} action="/settings/memory" />
        </section>
    );
}
