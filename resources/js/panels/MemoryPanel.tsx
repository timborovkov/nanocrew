import { Link, usePage } from '@inertiajs/react';

import MemoryList from '@/components/MemoryList';
import Tidyings from '@/components/memory/Tidyings';
import type { Memory, Nano, SharedProps } from '@/lib/types';

export default function MemoryPanel({ nano }: { nano: Nano }) {
    const { memories, nanosTidy } = usePage<
        SharedProps & { memories: Memory[]; nanosTidy: boolean }
    >().props;

    return (
        <div className="space-y-5 p-4">
            <p className="text-body-sm text-muted-foreground">
                Only {nano.name} reads this, and it adds to it by itself. What all your nanos should
                know goes in{' '}
                <Link href="/settings/memory" className="text-link hover:underline">
                    shared memory
                </Link>
                .{!nanosTidy && ' There you can also have it tidied at night.'}
            </p>
            <Tidyings />
            <MemoryList memories={memories} action={`/nanos/${nano.id}/memories`} />
        </div>
    );
}
