import { router } from '@inertiajs/react';
import { useState } from 'react';

import CopyLine from '@/components/CopyLine';
import Problem from '@/components/Problem';
import EventDoor from '@/components/routines/EventDoor';
import { Checkbox } from '@/components/ui/checkbox';
import { Label } from '@/components/ui/label';
import { GITHUB_EVENTS, whyRefused } from '@/lib/routines';
import { ifOffline, inBackground, inTurn } from '@/lib/saves';
import type { GithubEvent, Routine } from '@/lib/types';

interface Props {
    routine: Routine;
    archived: boolean;
}

/** Lets what happens in a repository on GitHub start a routine. */
export default function GithubCard({ routine, archived }: Props) {
    const { id, github_id, github_version: version, github_has_key: hasKey, waiting } = routine;

    return (
        <EventDoor
            title="GitHub"
            intro="Starts this routine when something happens in a repository."
            url={`/routines/${id}/github`}
            door={{ id: github_id, version, hasKey }}
            noun="GitHub"
            keyName="secret"
            refused={whyRefused(routine, archived)}
        >
            {(secret) => (
                <>
                    <CopyLine
                        label="Payload URL"
                        text={`${window.location.origin}/api/github/${github_id}`}
                    />
                    {secret && <CopyLine label="Secret" text={secret} />}
                    <p className="text-muted-foreground">
                        On GitHub, open the repository’s settings and add a webhook with these and
                        the content type application/json. Let it send the events you choose here.
                    </p>
                    <Events routine={routine} />
                    {waiting > 0 && (
                        <p role="status" className="text-muted-foreground">
                            {waiting === 1 ? '1 event waits' : `${waiting} events wait`} until it’s
                            done.
                        </p>
                    )}
                </>
            )}
        </EventDoor>
    );
}

/** What has to happen, saved right away. */
function Events({ routine }: { routine: Routine }) {
    const [saving, setSaving] = useState<GithubEvent[]>();
    const [problem, setProblem] = useState<string>();
    const chosen = saving ?? routine.github_events;

    function choose(event: GithubEvent, isOn: boolean) {
        const next = isOn ? [...chosen, event] : chosen.filter((other) => other !== event);

        setProblem(undefined);
        setSaving(next);
        inTurn((done) =>
            router.patch(
                `/routines/${routine.id}`,
                { github: next },
                {
                    ...inBackground,
                    ...ifOffline(setProblem),
                    onError: (errors) => setProblem(Object.values(errors)[0]),
                    onFinish: () => {
                        // Unless another choice was made in the meantime...
                        setSaving((latest) => (latest === next ? undefined : latest));
                        done();
                    },
                },
            ),
        );
    }

    return (
        <fieldset className="space-y-2 pointer-coarse:space-y-0">
            <legend className="mb-2 text-label text-muted-foreground">Starts it</legend>
            {GITHUB_EVENTS.map(({ event, label }) => {
                const isOn = chosen.includes(event);
                // It takes one. To have none, someone removes GitHub...
                const isLast = isOn && chosen.length === 1;

                return (
                    <Label
                        key={event}
                        className="gap-3 text-body font-normal pointer-coarse:min-h-10"
                    >
                        <Checkbox
                            checked={isOn}
                            readOnly={isLast}
                            onCheckedChange={(checked) => choose(event, checked)}
                        />
                        {label}
                    </Label>
                );
            })}
            <Problem text={problem} />
        </fieldset>
    );
}
