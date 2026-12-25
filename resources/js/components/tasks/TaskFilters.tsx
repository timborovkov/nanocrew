import { SearchIcon, UsersIcon } from 'lucide-react';
import { useRef } from 'react';

import { Face } from '@/components/tasks/signs';
import { Input } from '@/components/ui/input';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectSeparator,
    SelectTrigger,
} from '@/components/ui/select';
import type { DoerOption, Look } from '@/lib/tasks';

interface Props {
    look: Look;
    doers: DoerOption[];
    onLook: (next: Partial<Look>) => void;
}

/** Two quiet controls for the bar on top. */
export default function TaskFilters({ look, doers, onLook }: Props) {
    const who = doers.find(({ value }) => value === look.who);
    const isNobody = look.who === 'nobody';
    const waiting = useRef<ReturnType<typeof setTimeout>>(undefined);

    return (
        <div className="flex min-w-0 items-center gap-1">
            <div className="relative min-w-0">
                <SearchIcon
                    aria-hidden="true"
                    className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground"
                />
                <Input
                    type="search"
                    aria-label="Search tasks"
                    placeholder="Search"
                    className="w-9 border-transparent bg-transparent pr-1 pl-9 hover:bg-muted focus-visible:w-36 focus-visible:bg-background not-placeholder-shown:w-36 pointer-coarse:w-10 pointer-coarse:focus-visible:w-36 sm:w-26 sm:pr-2.5 sm:pl-8 sm:focus-visible:w-52 dark:bg-transparent dark:hover:bg-muted"
                    defaultValue={look.find}
                    maxLength={200}
                    onChange={(event) => {
                        const find = event.target.value;
                        clearTimeout(waiting.current);
                        waiting.current = setTimeout(() => onLook({ find }), 250);
                    }}
                />
            </div>
            <Select
                value={look.who}
                onValueChange={(next: string | null) => onLook({ who: next ?? '' })}
            >
                <SelectTrigger
                    aria-label={`Who does it: ${who?.label ?? (isNobody ? 'Nobody yet' : 'Everyone')}`}
                    className="max-w-40 border-transparent px-2.5 text-muted-foreground hover:bg-muted hover:text-foreground dark:bg-transparent dark:hover:bg-muted [&>svg:last-child]:hidden"
                >
                    {who ? <Face {...who} className="size-4.5" /> : <UsersIcon />}
                    <span className="hidden truncate @2xl/header:inline">
                        {who?.label ?? (isNobody ? 'Nobody yet' : 'Everyone')}
                    </span>
                </SelectTrigger>
                <SelectContent align="end" alignItemWithTrigger={false}>
                    <SelectItem value="">Everyone</SelectItem>
                    <SelectItem value="nobody">Nobody yet</SelectItem>
                    <SelectSeparator />
                    {doers.map((doer) => (
                        <SelectItem key={doer.value} value={doer.value}>
                            <span className="flex items-center gap-2">
                                <Face {...doer} className="size-4.5" /> {doer.label}
                            </span>
                        </SelectItem>
                    ))}
                </SelectContent>
            </Select>
        </div>
    );
}
