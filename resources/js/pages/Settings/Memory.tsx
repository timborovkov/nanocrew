import { Head, usePage } from '@inertiajs/react';

import Intro from '@/components/settings/Intro';
import MemoryList from '@/components/MemoryList';
import type { Memory, SharedProps } from '@/lib/types';

export default function SharedMemory({ memories }: { memories: Memory[] }) {
    const { space } = usePage<SharedProps>().props;

    return (
        <>
            <Head title="Shared memory" />
            <Intro>All nanos in {space.name} read this and can add to it.</Intro>
            <MemoryList memories={memories} action={`/spaces/${space.id}/memories`} />
        </>
    );
}
