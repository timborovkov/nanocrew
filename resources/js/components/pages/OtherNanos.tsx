import { router } from '@inertiajs/react';
import { useState } from 'react';

import Choice from '@/components/Choice';
import Problem from '@/components/Problem';
import type { NanoRole, OtherNano } from '@/lib/pages';
import { inBackground, orSay } from '@/lib/saves';

interface Props {
    page: number;
    nanoName: string;
    nanos: OtherNano[];
}

const ROLES: readonly { value: NanoRole; label: string }[] = [
    { value: 'viewer', label: 'Can look' },
    { value: 'participant', label: 'Can use it' },
    { value: 'editor', label: 'Can edit' },
];

/** What the other nanos of the space may do with something that one of them made. */
export default function OtherNanos({ page, nanoName, nanos }: Props) {
    const [error, setError] = useState<string>();
    const allowed = nanos.filter(({ role }) => role !== 'viewer').length;

    return (
        <details className="rounded-xl border">
            <summary className="cursor-pointer rounded-xl px-3 py-2.5 text-body font-medium outline-none hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring">
                Other nanos
                {allowed > 0 && (
                    <span className="font-normal text-muted-foreground">
                        {' '}
                        · {allowed === 1 ? 'One' : allowed} can change something
                    </span>
                )}
            </summary>
            <div className="space-y-3 px-3 pb-3">
                <p className="text-body-sm text-muted-foreground">
                    All nanos in this space can look at it. Those who can use it also answer
                    comments and change what it saves. Those who can edit change all of it, as{' '}
                    {nanoName} does. Whoever a nano works for can have it do that.
                </p>
                <ul className="divide-y">
                    {nanos.map(({ id, name, role }) => (
                        <li key={id} className="flex items-center gap-2 py-1.5">
                            <p className="min-w-0 flex-1 truncate text-body">{name}</p>
                            <Choice
                                aria-label={`What ${name} may do`}
                                size="sm"
                                className="w-auto"
                                value={role}
                                options={ROLES}
                                onChange={(next) =>
                                    router.put(
                                        `/pages/${page}/nanos/${id}`,
                                        { role: next },
                                        {
                                            ...inBackground,
                                            ...orSay(setError),
                                            onStart: () => setError(undefined),
                                        },
                                    )
                                }
                            />
                        </li>
                    ))}
                </ul>
                <Problem text={error} />
            </div>
        </details>
    );
}
