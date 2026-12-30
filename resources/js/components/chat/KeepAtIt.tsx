import { InfinityIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface Props {
    isOn: boolean;
    onToggle: () => void;
}

/** Has the nano go on with a message until it's done, for days if it takes that. */
export function KeepAtItButton({ isOn, onToggle }: Props) {
    return (
        <Button
            variant="ghost"
            size="icon"
            aria-label="Keep at it"
            aria-pressed={isOn}
            title="Keep at it until it’s done, for days if it takes that"
            className={cn('chat-later text-muted-foreground', isOn && 'bg-muted text-foreground')}
            onClick={onToggle}
        >
            <InfinityIcon />
        </Button>
    );
}

export function KeepAtItLine({ isOn }: Pick<Props, 'isOn'>) {
    return isOn ? (
        <p
            role="status"
            className="flex items-center gap-2 px-1.5 pt-1 pb-1.5 text-body-sm text-muted-foreground"
        >
            <InfinityIcon aria-hidden="true" className="size-3.5 shrink-0" />
            <span className="min-w-0">
                <span className="font-medium text-foreground">Keep at it</span> Works on this until
                it’s done
            </span>
        </p>
    ) : null;
}
