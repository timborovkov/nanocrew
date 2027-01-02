import { DownloadIcon, EllipsisIcon, XIcon } from 'lucide-react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { buttonVariants } from '@/components/ui/button-variants';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { queryOf } from '@/lib/activity-log';
import type { Log, LogFilter } from '@/lib/activity-log';
import { cn } from '@/lib/utils';

export interface Option {
    value: string;
    label: string;
}

const ALL = 'all';

interface Props {
    log: Log;
    areas: Option[];
    decisions: Option[];
    onFilter: (change: Partial<LogFilter>) => void;
}

/** What to show. The kind is in sight, and the rest is behind the dots, with the file. */
export default function LogFilters({ log, areas, decisions, onFilter }: Props) {
    const { filter } = log;

    return (
        <div className="flex flex-wrap items-center gap-2">
            <Choice
                aria-label="Kind"
                className="w-auto max-w-full"
                value={filter.area ?? ALL}
                options={[{ value: ALL, label: 'Everything' }, ...areas]}
                onChange={(area) => onFilter({ area: area === ALL ? null : area })}
            />
            <More log={log} decisions={decisions} onFilter={onFilter} />
            {chosen(log, decisions).map(({ key, name }) => (
                <Button
                    key={key}
                    variant="outline"
                    size="sm"
                    aria-label={`Stop showing only ${name}`}
                    className="max-w-full"
                    onClick={() => onFilter({ [key]: null })}
                >
                    <span className="truncate">{name}</span>
                    <XIcon />
                </Button>
            ))}
        </div>
    );
}

function More({ log, decisions, onFilter }: Omit<Props, 'areas'>) {
    const { filter, people, nanos, view } = log;
    const file = `/settings/activity/file?${new URLSearchParams(
        Object.entries(queryOf(view, filter)).map(([key, value]) => [key, String(value)]),
    )}`;
    const pick = (key: 'nano' | 'person') => (value: string) =>
        onFilter({ [key]: value === ALL ? null : Number(value) });
    const named = (all: string, list: { id: number; name: string }[]) => [
        { value: ALL, label: all },
        ...list.map(({ id, name }) => ({ value: String(id), label: name })),
    ];

    return (
        <Popover>
            <PopoverTrigger
                render={
                    <Button variant="ghost" size="icon" aria-label="More filters and the file" />
                }
            >
                <EllipsisIcon />
            </PopoverTrigger>
            <PopoverContent
                align="start"
                className="max-h-(--available-height) w-80 max-w-[calc(100vw-2rem)] gap-4 overflow-y-auto p-4"
            >
                {people.length > 0 && (
                    <Field label="Person">
                        {(control) => (
                            <Choice
                                {...control}
                                value={String(filter.person ?? ALL)}
                                options={named('Everyone', people)}
                                onChange={pick('person')}
                            />
                        )}
                    </Field>
                )}
                {nanos.length > 0 && (
                    <Field label="Nano">
                        {(control) => (
                            <Choice
                                {...control}
                                value={String(filter.nano ?? ALL)}
                                options={named('All nanos', nanos)}
                                onChange={pick('nano')}
                            />
                        )}
                    </Field>
                )}
                {view !== 'install' && (
                    <Field label="Who allowed it">
                        {(control) => (
                            <Choice
                                {...control}
                                value={filter.decision ?? ALL}
                                options={[{ value: ALL, label: 'Anyone or nobody' }, ...decisions]}
                                onChange={(decision) =>
                                    onFilter({ decision: decision === ALL ? null : decision })
                                }
                            />
                        )}
                    </Field>
                )}
                <div className="grid gap-2 sm:grid-cols-2">
                    <Day label="From" value={filter.from} onPick={(from) => onFilter({ from })} />
                    <Day label="Until" value={filter.to} onPick={(to) => onFilter({ to })} />
                </div>
                <a href={file} className={cn(buttonVariants({ variant: 'outline' }), 'w-full')}>
                    <DownloadIcon />
                    Download as CSV
                </a>
            </PopoverContent>
        </Popover>
    );
}

interface DayProps {
    label: string;
    value: string | null;
    onPick: (day: string | null) => void;
}

function Day({ label, value, onPick }: DayProps) {
    return (
        <Field label={label}>
            {(control) => (
                <Input
                    {...control}
                    type="date"
                    defaultValue={value ?? ''}
                    onChange={(event) => {
                        const day = event.target.value;

                        // While someone types a year, it goes through 0002 and 0202...
                        if (day === '' || day >= '2000') {
                            onPick(day || null);
                        }
                    }}
                />
            )}
        </Field>
    );
}

/** What's chosen behind the dots, so nobody wonders where the rest went. */
function chosen({ filter, people, nanos }: Log, decisions: Option[]) {
    const nameIn = (list: { id: number; name: string }[], id: number | null) =>
        id === null ? undefined : (list.find((one) => one.id === id)?.name ?? `Number ${id}`);
    const all: { key: keyof LogFilter; name: string | undefined }[] = [
        { key: 'person', name: nameIn(people, filter.person) },
        { key: 'nano', name: nameIn(nanos, filter.nano) },
        {
            key: 'decision',
            name: decisions.find(({ value }) => value === filter.decision)?.label,
        },
        { key: 'from', name: filter.from ? `From ${filter.from}` : undefined },
        { key: 'to', name: filter.to ? `Until ${filter.to}` : undefined },
    ];

    return all.flatMap(({ key, name }) => (name === undefined ? [] : [{ key, name }]));
}
