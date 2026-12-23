import type { VisitOptions } from '@inertiajs/core';
import { router } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { filesBefore } from '@/lib/places';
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
                {filesBefore(before)}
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
