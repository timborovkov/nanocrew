import { router } from '@inertiajs/react';
import { ChevronDownIcon } from 'lucide-react';
import { useState } from 'react';

import Choice from '@/components/Choice';
import Face from '@/components/Face';
import ShareRow from '@/components/pages/ShareRow';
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
        <details className="group">
            <summary className="flex cursor-pointer list-none items-center justify-between gap-4 rounded-lg outline-none focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-10 [&::-webkit-details-marker]:hidden">
                <span className="min-w-0 space-y-1">
                    <span className="block text-body font-medium">Other nanos</span>
                    <span className="block text-body-sm text-muted-foreground">
                        {allowed === 0
                            ? 'They can look at it.'
                            : `${allowed === 1 ? 'One' : allowed} can do more than look.`}
                    </span>
                </span>
                <ChevronDownIcon
                    aria-hidden
                    className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-180"
                />
            </summary>
            <div className="space-y-3 pt-3">
                <ul className="space-y-1">
                    {nanos.map((nano) => (
                        <ShareRow
                            key={nano.id}
                            sign={<Face nano={nano} className="size-8" />}
                            title={nano.name}
                            actions={
                                <Choice
                                    aria-label={`What ${nano.name} may do`}
                                    size="sm"
                                    isQuiet
                                    value={nano.role}
                                    options={ROLES}
                                    onChange={(role) =>
                                        router.put(
                                            `/pages/${page}/nanos/${nano.id}`,
                                            { role },
                                            {
                                                ...inBackground,
                                                ...orSay(setError),
                                                onStart: () => setError(undefined),
                                            },
                                        )
                                    }
                                />
                            }
                        />
                    ))}
                </ul>
                <p className="text-body-sm text-muted-foreground">
                    Who can use it also answers comments and changes what it saves. Who can edit
                    changes all of it, as {nanoName} does, for anyone it works for.
                </p>
                <Problem text={error} />
            </div>
        </details>
    );
}
