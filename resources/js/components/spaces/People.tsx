import { router } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { Badge } from '@/components/ui/badge';
import { inBackground, orSay } from '@/lib/saves';
import type { Space, SpacePerson } from '@/lib/types';

interface Props {
    space: Space;
    members: SpacePerson[];
}

/** Who's in a space. Owners decide who stays, and who decides with them. */
export default function People({ space, members }: Props) {
    const [error, setError] = useState<string>();
    const decides = space.role === 'owner';
    const options = {
        ...inBackground,
        ...orSay(setError),
        onStart: () => setError(undefined),
        onError: (errors: Record<string, string>) => setError(errors.member),
    };

    return (
        <section aria-labelledby="people" className="space-y-3">
            <h3 id="people" className="text-body font-medium">
                People
            </h3>
            <ul className="divide-y rounded-xl border bg-card">
                {members.map((member) => (
                    <li key={member.id} className="flex flex-wrap items-center gap-2 px-3 py-2.5">
                        <div className="min-w-0 flex-1">
                            <p className="flex items-center gap-2 text-body">
                                <span className="truncate">{member.name}</span>
                                {member.is_you && <Badge variant="secondary">You</Badge>}
                                {member.role === 'owner' && <Badge variant="outline">Owner</Badge>}
                            </p>
                            {member.email && (
                                <p className="truncate text-body-sm text-muted-foreground">
                                    {member.email}
                                </p>
                            )}
                        </div>
                        {decides && !member.is_you && (
                            <div className="flex gap-2">
                                {member.role === 'member' && (
                                    <ConfirmButton
                                        label="Make owner"
                                        title={`Make ${member.name} an owner?`}
                                        action="Make owner"
                                        size="sm"
                                        variant="outline"
                                        onConfirm={() =>
                                            router.put(`/members/${member.id}/owner`, {}, options)
                                        }
                                    >
                                        Owners can invite and remove people, you included, and
                                        delete the space.
                                    </ConfirmButton>
                                )}
                                <ConfirmButton
                                    label="Remove"
                                    title={`Remove ${member.name}?`}
                                    action="Remove"
                                    size="sm"
                                    onConfirm={() =>
                                        router.delete(`/members/${member.id}`, options)
                                    }
                                >
                                    They lose this space at once, and what’s running for them stops.
                                    Their messages and nanos stay, and their routines are paused and
                                    pass to you.
                                </ConfirmButton>
                            </div>
                        )}
                    </li>
                ))}
            </ul>
            {error && (
                <p role="alert" className="text-body-sm text-destructive">
                    {error}
                </p>
            )}
        </section>
    );
}
