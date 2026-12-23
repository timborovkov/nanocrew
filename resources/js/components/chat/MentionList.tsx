import { UsersIcon } from 'lucide-react';

import Glyph from '@/components/Glyph';
import type { Choice } from '@/lib/mentions';
import { cn } from '@/lib/utils';

interface Props {
    id: string;
    choices: Choice[];
    active: number;
    onPick: (choice: Choice) => void;
}

/** The nanos to mention, above the message box. The keyboard stays in the box. */
export default function MentionList({ id, choices, active, onPick }: Props) {
    return (
        <ul
            id={id}
            role="listbox"
            aria-label="Mention"
            className="mb-2 max-h-60 w-full max-w-72 overflow-y-auto rounded-xl border bg-popover p-1 text-popover-foreground"
        >
            {choices.map((choice, index) => (
                <li
                    key={choice.nano?.id ?? 'everyone'}
                    id={`${id}-${index}`}
                    role="option"
                    aria-selected={index === active}
                    // Taking the focus would close the list before the click counts...
                    onPointerDown={(event) => {
                        event.preventDefault();
                        onPick(choice);
                    }}
                    className={cn(
                        'flex cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 text-body hover:bg-accent',
                        index === active && 'bg-accent',
                    )}
                >
                    {choice.nano ? (
                        <Glyph
                            seed={choice.nano.glyph}
                            color={choice.nano.color}
                            className="size-5"
                        />
                    ) : (
                        <UsersIcon className="size-5 text-muted-foreground" />
                    )}
                    <span className="truncate">{choice.name}</span>
                    {choice.nano?.role && (
                        <span className="min-w-0 flex-1 truncate text-body-sm text-muted-foreground">
                            {choice.nano.role}
                        </span>
                    )}
                </li>
            ))}
        </ul>
    );
}
