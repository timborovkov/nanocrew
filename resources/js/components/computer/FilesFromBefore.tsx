import type { VisitOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import type { FilesBefore, Nano } from '@/lib/types';

interface Props {
    nano: Nano;
    before: FilesBefore;
    busy: boolean;
    visit: VisitOptions;
}

/** Offers to bring over what a nano had on its computer before computers moved. */
export default function FilesFromBefore({ nano, before, busy, visit }: Props) {
    const { state, problem } = before;

    return (
        <div className="flex flex-wrap items-center gap-2 rounded-xl border p-3">
            <p className="min-w-0 flex-1 text-body-sm text-muted-foreground" role="status">
                {about(before)}
                {problem && <span className="block text-destructive">{problem}</span>}
            </p>
            {state === 'waiting' && (
                <Button
                    variant="outline"
                    size="sm"
                    disabled={busy}
                    onClick={() => router.post(`/nanos/${nano.id}/computer/files`, {}, visit)}
                >
                    Bring files over
                </Button>
            )}
        </div>
    );
}

function about({ state, folders }: FilesBefore): string {
    if (state === 'waiting') {
        return 'Computers moved, and this one started empty. The files from before are still on the old one.';
    }

    if (state === 'moving') {
        return 'Bringing the files from before over. The nano waits until that’s done.';
    }

    return folders.length > 0
        ? `The files from before are in ${folders.join(' and ')}, next to the newer ones.`
        : 'The files from before were brought over.';
}
