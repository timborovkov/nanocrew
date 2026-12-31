import { Link, router } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import AgentLogo from '@/components/coding/AgentLogo';
import WorkplaceDialog from '@/components/coding/WorkplaceDialog';
import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import Setting from '@/components/settings/Setting';
import { Button } from '@/components/ui/button';
import { startsFrom } from '@/lib/coding';
import type { CodingAgent, Workplace } from '@/lib/coding';
import { whoMayUse } from '@/lib/keychain';
import { ifOffline } from '@/lib/saves';
import type { Pickable } from '@/lib/types';

interface Props {
    signedIn: CodingAgent[];
    workplaces: Workplace[];
    nanos: Pickable[];
}

/** Where nanos can have a coding agent work. */
export default function Workplaces({ signedIn, workplaces, nanos }: Props) {
    const [open, setOpen] = useState<Workplace | 'new'>();
    const [problem, setProblem] = useState<string>();

    return (
        <Setting
            id="workplaces"
            title="Code workplaces"
            about={
                <>
                    <p>
                        A code workplace is a repository that your nanos can have a coding agent
                        work in. Ask a nano to set one up, or for a change or a review there.
                    </p>
                    <p>
                        The agent does everything there without asking, with what your{' '}
                        <Link className="text-link underline" href="/settings/connections">
                            GitHub connection
                        </Link>{' '}
                        may do if you turned that on for <code>git</code> and <code>gh</code>.
                    </p>
                </>
            }
        >
            <Problem text={problem} className="mb-4" />
            {workplaces.length === 0 && (
                <p className="mb-4 text-body font-medium">
                    Your nanos can’t use a coding agent yet. Ask one to add a repository, or do it
                    here.
                </p>
            )}
            {workplaces.length > 0 && (
                <ul className="mb-4 divide-y overflow-hidden rounded-xl border">
                    {workplaces.map((workplace) => (
                        <WorkplaceRow
                            key={workplace.id}
                            workplace={workplace}
                            nanos={nanos}
                            onChange={() => setOpen(workplace)}
                            onProblem={setProblem}
                        />
                    ))}
                </ul>
            )}
            <Button variant="outline" onClick={() => setOpen('new')}>
                <PlusIcon /> New code workplace
            </Button>
            {open && (
                <WorkplaceDialog
                    signedIn={signedIn}
                    workplace={open === 'new' ? undefined : open}
                    onClose={() => setOpen(undefined)}
                />
            )}
        </Setting>
    );
}

interface RowProps {
    workplace: Workplace;
    nanos: Pickable[];
    onChange: () => void;
    onProblem: (problem: string | undefined) => void;
}

function WorkplaceRow({ workplace, nanos, onChange, onProblem }: RowProps) {
    const { id, name } = workplace;

    function remove() {
        onProblem(undefined);
        router.delete(`/settings/coding/workplaces/${id}`, {
            preserveScroll: true,
            ...ifOffline(onProblem),
        });
    }

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
            <AgentLogo agent={workplace.agent} />
            <div className="min-w-48 flex-1">
                <p dir="auto" className="text-body font-medium wrap-anywhere">
                    {name}
                </p>
                <p className="text-body-sm wrap-anywhere">{startsFrom(workplace)}</p>
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    {whoMayUse(workplace, nanos)}
                </p>
            </div>
            <div className="flex gap-2">
                <Button
                    variant="outline"
                    size="sm"
                    aria-label={`Change ${name}`}
                    onClick={onChange}
                >
                    Change
                </Button>
                <ConfirmButton
                    label="Delete"
                    size="sm"
                    title={`Delete ${name}?`}
                    action="Delete"
                    onConfirm={remove}
                >
                    Nanos can’t have anything done there any more. What’s under way goes on, and
                    nothing changes on GitHub.
                </ConfirmButton>
            </div>
        </li>
    );
}
