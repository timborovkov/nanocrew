import { UsersIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface Props {
    isOn: boolean;
    onToggle: () => void;
}

/** Has messages go only to the other people in a group, so no nano answers. */
export function ForPeopleButton({ isOn, onToggle }: Props) {
    return (
        <Button
            variant="ghost"
            size="icon"
            aria-label="Only for people"
            aria-pressed={isOn}
            title="Only for people: no nano answers"
            className={cn('chat-later text-muted-foreground', isOn && 'bg-muted text-foreground')}
            onClick={onToggle}
        >
            <UsersIcon />
        </Button>
    );
}

/** What that means for the message being written. `named` is who it names, which keeps it from being sent. */
export function ForPeopleLine({ named }: { named?: string }) {
    return (
        <p
            role="status"
            className="flex items-start gap-2 px-1.5 pt-1 pb-1.5 text-body-sm text-muted-foreground"
        >
            <UsersIcon aria-hidden="true" className="mt-0.75 size-3.5 shrink-0" />
            <span className="min-w-0 wrap-anywhere">
                <span className="font-medium text-foreground">Only for people</span>{' '}
                {named
                    ? `This names ${named}. Take out the @, or turn this off to ask.`
                    : 'Nanos don’t answer, but read it the next time they’re asked.'}
            </span>
        </p>
    );
}

/** Stands under a message that was only for people. */
export function ForPeopleNote() {
    return (
        <p
            data-from="note"
            className="flex max-w-full items-center gap-1 self-end text-label text-muted-foreground"
        >
            <UsersIcon aria-hidden="true" className="size-3.5 shrink-0" />
            Only for people
        </p>
    );
}
