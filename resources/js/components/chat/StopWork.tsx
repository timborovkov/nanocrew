import { router } from '@inertiajs/react';
import { SquareIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';

interface Props {
    name: string;
    address: string;
    /** Whether it's on a card, where there's room for more than a small sign. */
    framed?: boolean;
}

/** Stops this one subagent or coding agent. Its nano and the others go on. */
export default function StopWork({ name, address, framed = false }: Props) {
    function stop() {
        // Async, or it would cancel a message that's on its way...
        const options = { async: true, preserveScroll: true, preserveState: true };

        router.post(address, {}, options);
    }

    return (
        <Button
            variant={framed ? 'outline' : 'ghost'}
            size={framed ? 'icon-sm' : 'icon-xs'}
            aria-label={`Stop ${name}`}
            className="shrink-0 text-muted-foreground"
            onClick={stop}
        >
            <SquareIcon className="size-2.5 fill-current" />
        </Button>
    );
}
