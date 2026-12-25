import { Link, usePage } from '@inertiajs/react';
import { PlusIcon, XIcon } from 'lucide-react';
import { useRef, useState } from 'react';

import Problem from '@/components/Problem';
import WhenFields from '@/components/routines/WhenFields';
import { Button } from '@/components/ui/button';
import { MAX_SCHEDULES, NEW_WHEN } from '@/lib/schedules';
import type { SharedProps, When } from '@/lib/types';

interface Props {
    when: When[];
    errors: Record<string, string | undefined>;
    onChange: (when: When[]) => void;
}

let keysSoFar = 0;

// `crypto.randomUUID` isn't there on a plain http address...
function newKey() {
    keysSoFar += 1;

    return keysSoFar;
}

/** All schedules of a routine. When some fall together, they start it once. */
export default function Schedules({ when, errors, onChange }: Props) {
    // Schedules have no ids, and a field that holds what someone types must stay with its own...
    const [keys, setKeys] = useState(() => when.map(() => newKey()));
    const add = useRef<HTMLButtonElement>(null);
    const usesClock = when.some(({ kind }) => kind !== 'interval');

    function append() {
        setKeys([...keys, newKey()]);
        onChange([...when, NEW_WHEN]);
    }

    function remove(index: number) {
        setKeys(keys.toSpliced(index, 1));
        onChange(when.toSpliced(index, 1));
        // The button that had the focus is about to go...
        add.current?.focus();
    }

    return (
        <div className="space-y-4">
            {when.map((schedule, index) => (
                <WhenFields
                    key={keys[index]}
                    label={index === 0 ? 'When to run' : `Schedule ${index + 1}`}
                    when={schedule}
                    errors={errorsOf(index, errors)}
                    action={
                        <Button
                            variant="ghost"
                            size="icon"
                            aria-label={`Remove schedule ${index + 1}`}
                            onClick={() => remove(index)}
                        >
                            <XIcon />
                        </Button>
                    }
                    onChange={(next) => onChange(when.with(index, next))}
                />
            ))}
            {when.length === 0 && (
                <p className="text-body-sm text-muted-foreground">
                    Without a schedule, it only runs when you or an event starts it.
                </p>
            )}
            <Button
                ref={add}
                variant="secondary"
                size="sm"
                // Not `disabled`, which would lose the focus...
                aria-disabled={when.length >= MAX_SCHEDULES}
                onClick={() => when.length < MAX_SCHEDULES && append()}
            >
                <PlusIcon /> Add schedule
            </Button>
            <Problem text={errors.when} />
            {usesClock && <ClockNote />}
        </div>
    );
}

/** What's wrong with one schedule, by field. */
function errorsOf(index: number, errors: Props['errors']): Props['errors'] {
    const start = `when.${index}.`;

    return Object.fromEntries(
        Object.entries(errors)
            .filter(([field]) => field.startsWith(start))
            .map(([field, problem]) => [field.slice(start.length), problem]),
    );
}

function ClockNote() {
    const { timezone } = usePage<SharedProps>().props;

    return (
        <p className="text-body-sm text-muted-foreground">
            Times are in{' '}
            <Link href="/settings/general#timezone" className="text-link hover:underline">
                {(timezone ?? 'UTC').replaceAll('_', ' ')}
            </Link>
            .
        </p>
    );
}
