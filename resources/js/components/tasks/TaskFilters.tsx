import { useRef } from 'react';

import Choice from '@/components/Choice';
import { Input } from '@/components/ui/input';
import type { Look } from '@/lib/tasks';

interface Props {
    look: Look;
    doers: { value: string; label: string }[];
    onLook: (next: Partial<Look>) => void;
}

export default function TaskFilters({ look, doers, onLook }: Props) {
    const waiting = useRef<ReturnType<typeof setTimeout>>(undefined);

    return (
        <div className="flex min-w-0 flex-1 basis-72 gap-2">
            <Input
                type="search"
                aria-label="Search tasks"
                placeholder="Search"
                className="min-w-0 flex-1"
                defaultValue={look.find}
                maxLength={200}
                onChange={(event) => {
                    const find = event.target.value;
                    clearTimeout(waiting.current);
                    waiting.current = setTimeout(() => onLook({ find }), 250);
                }}
            />
            <Choice
                aria-label="Who does it"
                className="w-40 shrink-0"
                value={look.who}
                options={[
                    { value: '', label: 'Everyone' },
                    { value: 'nobody', label: 'Nobody yet' },
                    ...doers,
                ]}
                onChange={(who) => onLook({ who })}
            />
        </div>
    );
}
