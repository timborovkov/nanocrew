import { usePage } from '@inertiajs/react';
import { SquareSlashIcon } from 'lucide-react';
import { useId, useState } from 'react';
import type { KeyboardEvent } from 'react';

import { Button } from '@/components/ui/button';
import { choicesOf, commandIn, isCommand, offered } from '@/lib/commands';
import type { Command } from '@/lib/commands';
import { afterMentions } from '@/lib/mentions';
import type { MessageForm } from '@/lib/message';
import { findChoices, slashQuery, stillClosedAt } from '@/lib/skills';
import type { SkillChoice } from '@/lib/types';
import { cn } from '@/lib/utils';

const optionId = (list: string, name: string) => `${list}-${name}`;

type Choice = SkillChoice | Command;

/**
 * Picks a skill for a message that starts with `/`, after the nanos it names, or a command, which is
 * a message of its own.
 */
export function useSkillPicker(
    { text, whole, write, refuse }: MessageForm,
    commands: Command[],
    nanos: { name: string }[] = [],
) {
    const { skills = [] } = usePage<{ skills?: SkillChoice[] }>().props;
    const id = useId();
    const start = afterMentions(
        text,
        nanos.map(({ name }) => name),
    );
    const choices = choicesOf(skills, start === 0 ? commands : []);
    // Only the first words of a message can pick one...
    const isFirst = whole.trim() === text.trim();
    const query = isFirst ? slashQuery(text.slice(start)) : undefined;
    const [marked, setMarked] = useState({ query, at: 0 });
    const [closedAt, setClosedAt] = useState<string>();

    if (closedAt !== stillClosedAt(closedAt, text)) {
        setClosedAt(undefined);
    }

    const found =
        query === undefined || text === closedAt ? [] : findChoices(offered(choices), query);
    // Typing more starts at the top again...
    const at = marked.query === query ? Math.min(marked.at, found.length - 1) : 0;
    const current = found[at];

    function run(command: Command) {
        refuse(command.unavailable);

        if (!command.unavailable) {
            write('', 0);
            command.run();
        }
    }

    function pick(choice: Choice) {
        if (isCommand(choice)) {
            run(choice);
        } else {
            const filled = `${text.slice(0, start)}/${choice.name} `;
            write(filled, filled.length);
        }
    }

    /** Whether what's written was a command, and not for the nano. */
    function runWritten(): boolean {
        const command = isFirst ? commandIn(text, choices) : undefined;

        if (command) {
            run(command);
        }

        return command !== undefined;
    }

    /** Whether the key was for the list, and not for the message. */
    function onKey(event: KeyboardEvent): boolean {
        if (!current || event.nativeEvent.isComposing || event.shiftKey) {
            return false;
        }

        switch (event.key) {
            case 'ArrowDown':
            case 'ArrowUp': {
                const step = event.key === 'ArrowDown' ? 1 : found.length - 1;
                setMarked({ query, at: (at + step) % found.length });
                break;
            }
            case 'Enter':
            case 'Tab':
                pick(current);
                break;
            case 'Escape':
                setClosedAt(text);
                break;
            default:
                return false;
        }

        event.preventDefault();

        return true;
    }

    return {
        onKey,
        runWritten,
        isOpen: current !== undefined,
        list: { id, found, current, onPick: pick },
        /** For the box the message is written in. */
        control: {
            role: 'combobox',
            'aria-autocomplete': 'list',
            'aria-expanded': current !== undefined,
            'aria-controls': current && id,
            'aria-activedescendant': current && optionId(id, current.name),
        } as const,
    };
}

type Picker = ReturnType<typeof useSkillPicker>;

/** The skills and commands that fit what was typed. The focus stays in the message. */
export default function SkillPicker({ id, found, current, onPick }: Picker['list']) {
    if (!current) {
        return null;
    }

    return (
        <div
            id={id}
            role="listbox"
            aria-label="Skills and commands"
            className="mb-2 max-h-64 overflow-y-auto rounded-xl border bg-popover p-1 text-popover-foreground"
        >
            {found.map((choice) => (
                <Option
                    key={choice.name}
                    id={optionId(id, choice.name)}
                    choice={choice}
                    isCurrent={choice === current}
                    onPick={onPick}
                />
            ))}
        </div>
    );
}

interface OptionProps {
    id: string;
    choice: Choice;
    isCurrent: boolean;
    onPick: (choice: Choice) => void;
}

function Option({ id, choice, isCurrent, onPick }: OptionProps) {
    return (
        <button
            // The arrow keys can go past what's on screen...
            ref={(option) => {
                if (isCurrent) {
                    option?.scrollIntoView({ block: 'nearest' });
                }
            }}
            id={id}
            type="button"
            role="option"
            aria-selected={isCurrent}
            tabIndex={-1}
            // Or the message would lose the focus...
            onPointerDown={(event) => event.preventDefault()}
            onClick={() => onPick(choice)}
            className={cn(
                'block w-full rounded-lg px-3 py-2 text-left hover:bg-accent',
                isCurrent && 'bg-accent',
            )}
        >
            <span className="flex items-baseline gap-3">
                <span className="min-w-0 flex-1 truncate text-body font-medium">
                    /{choice.name}
                </span>
                <span className="shrink-0 text-label text-muted-foreground">
                    {isCommand(choice) ? 'Command' : 'Skill'}
                </span>
            </span>
            <span className="block truncate text-body-sm text-muted-foreground">
                {choice.description}
            </span>
        </button>
    );
}

interface SlashButtonProps {
    message: MessageForm;
    isOpen: boolean;
    /** Puts the focus in the box, where the rest is typed. */
    onPress: () => void;
}

/** Shows what there is to pick, for whoever doesn't know about `/`. It only works in an empty box. */
export function SlashButton({
    message: { whole, text, write },
    isOpen,
    onPress,
}: SlashButtonProps) {
    if ((text !== '' || whole !== '') && !isOpen) {
        return null;
    }

    return (
        <Button
            variant="ghost"
            size="icon"
            aria-label="Skills and commands"
            aria-expanded={isOpen}
            title="Skills and commands (/)"
            className={cn(
                'chat-focused text-muted-foreground',
                isOpen && 'bg-muted text-foreground',
            )}
            onClick={() => {
                write(isOpen ? '' : '/', isOpen ? 0 : 1);
                onPress();
            }}
        >
            <SquareSlashIcon />
        </Button>
    );
}
