import { router } from '@inertiajs/react';
import { SquareIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import type { Subagent } from '@/lib/types';

/** Stops this one. Its nano and the others go on. */
export default function StopSubagent({ subagent }: { subagent: Subagent }) {
    function stop() {
        // Async, or it would cancel a message that's on its way...
        const options = { async: true, preserveScroll: true, preserveState: true };

        router.post(`/subagents/${subagent.id}/stop`, {}, options);
    }

    return (
        <Button
            variant="ghost"
            size="icon-xs"
            aria-label={`Stop ${subagent.name}`}
            className="shrink-0 text-muted-foreground"
            onClick={stop}
        >
            <SquareIcon className="size-2.5 fill-current" />
        </Button>
    );
}
