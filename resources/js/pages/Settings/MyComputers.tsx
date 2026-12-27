import { Head, router } from '@inertiajs/react';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import ComputerDialog from '@/components/own-computers/ComputerDialog';
import ConnectDialog from '@/components/own-computers/ConnectDialog';
import Problem from '@/components/Problem';
import Intro from '@/components/settings/Intro';
import Setting from '@/components/settings/Setting';
import { Button } from '@/components/ui/button';
import { whoMayUse } from '@/lib/keychain';
import { howItIs } from '@/lib/own-computers';
import type { OwnComputer } from '@/lib/own-computers';
import { reveal } from '@/lib/reveal';
import { ifOffline } from '@/lib/saves';
import type { Pickable } from '@/lib/types';

interface Props {
    computers: OwnComputer[];
    nanos: Pickable[];
    /** Of this Nanocrew, which the program goes with. */
    version: string;
}

export default function MyComputers({ computers, nanos, version }: Props) {
    const [open, setOpen] = useState<number | 'new'>();
    const [problem, setProblem] = useState<string>();
    const changing = computers.find(({ id }) => id === open);

    return (
        <>
            <Head title="My computers" />
            <Intro>
                Let nanos run commands on your own Mac or Linux computer, with your files and
                programs. Everything else they do stays on their own computers.
            </Intro>
            <Setting
                id="my-computers"
                title="Computers"
                about={
                    <>
                        <p>
                            A command there can do all that you can do in a terminal. You pick which
                            nanos may use a computer, and you say yes to each command unless you
                            turn that off.
                        </p>
                        <p>
                            Only you can use them, also in a shared space. Nanos use them in their
                            own chat with you and in your routines, never in a group. What a nano
                            writes about it is for everyone in the space.
                        </p>
                    </>
                }
            >
                <Problem text={problem} className="mb-4" />
                {computers.length === 0 ? (
                    <p className="mb-4 text-body font-medium">
                        No computer is connected. It takes a small program there, and a few minutes.
                    </p>
                ) : (
                    <ul className="mb-4 divide-y overflow-hidden rounded-xl border">
                        {computers.map((computer) => (
                            <ComputerRow
                                key={computer.id}
                                computer={computer}
                                nanos={nanos}
                                onChange={() => setOpen(computer.id)}
                                onProblem={setProblem}
                            />
                        ))}
                    </ul>
                )}
                <Button variant="outline" onClick={() => setOpen('new')}>
                    <PlusIcon /> Connect a computer
                </Button>
            </Setting>
            {open === 'new' && (
                <ConnectDialog
                    computers={computers}
                    version={version}
                    onPick={setOpen}
                    onClose={() => setOpen(undefined)}
                />
            )}
            {changing && <ComputerDialog computer={changing} onClose={() => setOpen(undefined)} />}
        </>
    );
}

interface RowProps {
    computer: OwnComputer;
    nanos: Pickable[];
    onChange: () => void;
    onProblem: (problem: string | undefined) => void;
}

function ComputerRow({ computer, nanos, onChange, onProblem }: RowProps) {
    const { id, name, system, runs_as: runsAs, replaced_at: replacedAt } = computer;

    function disconnect() {
        onProblem(undefined);
        router.delete(`/settings/my-computers/${id}`, {
            preserveScroll: true,
            ...ifOffline(onProblem),
        });
    }

    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
            <div className="min-w-48 flex-1">
                <p dir="auto" className="text-body font-medium wrap-anywhere">
                    {name}
                </p>
                <p className="text-body-sm wrap-anywhere">
                    {reveal(system)}, as {reveal(runsAs)}
                </p>
                <p role="status" className="text-body-sm wrap-anywhere">
                    {howItIs(computer)}
                </p>
                <p className="text-body-sm wrap-anywhere text-muted-foreground">
                    {whoMayUse(computer, nanos)}
                </p>
                {replacedAt && (
                    <p className="text-body-sm text-destructive">
                        A second program connected with its key. If you didn’t copy its files to
                        another computer, disconnect it and connect it again.
                    </p>
                )}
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
                    label="Disconnect"
                    size="sm"
                    title={`Disconnect ${name}?`}
                    action="Disconnect"
                    onConfirm={disconnect}
                >
                    What nanos run there ends, and no nano can use it any more. The program stays on
                    it until you run <code>nanocrew-link uninstall</code> there.
                </ConfirmButton>
            </div>
        </li>
    );
}
