import { useId } from 'react';

import Glyph from '@/components/Glyph';
import { Checkbox } from '@/components/ui/checkbox';
import type { Face } from '@/lib/types';

/** The server has the same limits, in `handlers/groups.rs`. */
export const MIN_MEMBERS = 2;
export const MAX_MEMBERS = 10;

interface Props {
    nanos: Member[];
    selected: number[];
    onChange: (selected: number[]) => void;
    error?: string;
}

type Member = Face & { role?: string };

/** Tick who is in a group. */
export default function MemberPicker({ nanos, selected, onChange, error }: Props) {
    const note = useId();
    const chosen = new Set(selected);

    function toggle(id: number, join: boolean) {
        const next = new Set(chosen);

        if (join) {
            next.add(id);
        } else {
            next.delete(id);
        }

        onChange([...next]);
    }

    return (
        <fieldset aria-describedby={note} className="min-w-0 space-y-1.5">
            <legend className="contents text-body font-medium">Nanos</legend>
            <div className="divide-y rounded-lg border">
                {nanos.map((nano) => (
                    <Choice
                        key={nano.id}
                        nano={nano}
                        checked={chosen.has(nano.id)}
                        disabled={!chosen.has(nano.id) && chosen.size >= MAX_MEMBERS}
                        onToggle={toggle}
                    />
                ))}
            </div>
            {error ? (
                <p id={note} role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            ) : (
                <p id={note} className="text-body-sm text-muted-foreground">
                    {chosen.size} chosen. A group has {MIN_MEMBERS} to {MAX_MEMBERS} nanos.
                </p>
            )}
        </fieldset>
    );
}

interface ChoiceProps {
    nano: Member;
    checked: boolean;
    disabled: boolean;
    onToggle: (id: number, join: boolean) => void;
}

function Choice({ nano, checked, disabled, onToggle }: ChoiceProps) {
    const id = useId();

    return (
        <div className="flex items-center gap-3 px-3">
            <Checkbox
                id={id}
                checked={checked}
                disabled={disabled}
                onCheckedChange={(join) => onToggle(nano.id, join)}
            />
            <label htmlFor={id} className="flex min-w-0 flex-1 items-center gap-2 py-2.5">
                <Glyph seed={nano.glyph} color={nano.color} className="size-6" />
                <span className="min-w-0 truncate text-body">{nano.name}</span>
                <span className="min-w-0 flex-1 basis-0 truncate text-body-sm text-muted-foreground">
                    {nano.role}
                </span>
            </label>
        </div>
    );
}
