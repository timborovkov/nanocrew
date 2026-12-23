import { usePage } from '@inertiajs/react';
import { useId, useState } from 'react';
import type { KeyboardEvent } from 'react';

import { afterMentions } from '@/lib/mentions';
import type { MessageForm } from '@/lib/message';
import { findSkills, slashQuery, stillClosedAt } from '@/lib/skills';
import type { SkillChoice } from '@/lib/types';
import { cn } from '@/lib/utils';

const optionId = (list: string, name: string) => `${list}-${name}`;

/** Picks a skill for a message that starts with `/`, after the nanos it names. */
export function useSkillPicker({ text, write }: MessageForm, nanos: { name: string }[] = []) {
    const { skills = [] } = usePage<{ skills?: SkillChoice[] }>().props;
    const id = useId();
    const start = afterMentions(
        text,
        nanos.map(({ name }) => name),
    );
    const query = slashQuery(text.slice(start));
    const [marked, setMarked] = useState({ query, at: 0 });
    const [closedAt, setClosedAt] = useState<string>();

    if (closedAt !== stillClosedAt(closedAt, text)) {
        setClosedAt(undefined);
    }

    const found = query === undefined || text === closedAt ? [] : findSkills(skills, query);
    // Typing more starts at the top again...
    const at = marked.query === query ? Math.min(marked.at, found.length - 1) : 0;
    const current = found[at];

    function pick({ name }: SkillChoice) {
        const filled = `${text.slice(0, start)}/${name} `;
        write(filled, filled.length);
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

/** The skills that fit what was typed. The focus stays in the message. */
export default function SkillPicker({ id, found, current, onPick }: Picker['list']) {
    if (!current) {
        return null;
    }

    return (
        <div
            id={id}
            role="listbox"
            aria-label="Skills"
            className="mb-2 max-h-64 overflow-y-auto rounded-xl border bg-popover p-1 text-popover-foreground"
        >
            {found.map((skill) => (
                <Option
                    key={skill.name}
                    id={optionId(id, skill.name)}
                    skill={skill}
                    isCurrent={skill === current}
                    onPick={onPick}
                />
            ))}
        </div>
    );
}

interface OptionProps {
    id: string;
    skill: SkillChoice;
    isCurrent: boolean;
    onPick: (skill: SkillChoice) => void;
}

function Option({ id, skill, isCurrent, onPick }: OptionProps) {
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
            onClick={() => onPick(skill)}
            className={cn(
                'block w-full rounded-lg px-3 py-2 text-left hover:bg-accent',
                isCurrent && 'bg-accent',
            )}
        >
            <span className="block truncate text-body font-medium">/{skill.name}</span>
            <span className="block truncate text-body-sm text-muted-foreground">
                {skill.description}
            </span>
        </button>
    );
}
