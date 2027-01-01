import { Head, usePage } from '@inertiajs/react';

import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import MemoryList from '@/components/MemoryList';
import TidyingSwitch from '@/components/memory/TidyingSwitch';
import type { Memory, SharedProps } from '@/lib/types';

interface Props {
    memories: Memory[];
    nanosTidy: boolean;
}

export default function SharedMemory({ memories, nanosTidy }: Props) {
    const { space } = usePage<SharedProps>().props;

    return (
        <>
            <Head title="Shared memory" />
            <Intro>All nanos in {space.name} read this and can add to it.</Intro>
            <div className="mb-8">
                <MemoryList memories={memories} action={`/spaces/${space.id}/memories`} />
            </div>
            <Setting
                id="tidying"
                title="Tidying at night"
                about="Merges what a nano remembers twice, updates what changed, and forgets what’s over. What you wrote yourself and shared memory stay as they are. You see each change in the nano’s memory, and can undo it for seven days."
            >
                <TidyingSwitch isOn={nanosTidy} />
            </Setting>
        </>
    );
}
