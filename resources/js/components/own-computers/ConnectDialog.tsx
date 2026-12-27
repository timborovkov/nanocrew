import { useHttp } from '@inertiajs/react';
import { useState } from 'react';
import type { ReactNode } from 'react';

import CopyLine from '@/components/CopyLine';
import Problem from '@/components/Problem';
import Segments from '@/components/Segments';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { downloadCommand, newComputer, PROGRAM } from '@/lib/own-computers';
import type { OwnComputer, System } from '@/lib/own-computers';

const SYSTEMS: { value: System; label: string }[] = [
    { value: 'macos', label: 'macOS' },
    { value: 'linux', label: 'Linux' },
];

interface Props {
    computers: OwnComputer[];
    version: string;
    /** Goes on to who may use it. */
    onPick: (id: number) => void;
    onClose: () => void;
}

/** Shows how to connect a computer, and says once that worked. */
export default function ConnectDialog({ computers, version, onPick, onClose }: Props) {
    const [before] = useState(() => computers.map(({ id }) => id));
    const connected = newComputer(before, computers);

    return (
        <Dialog open onOpenChange={(open) => !open && onClose()}>
            <DialogContent size="md">
                <DialogHeader>
                    <DialogTitle>
                        {connected ? `${connected.name} is connected` : 'Connect a computer'}
                    </DialogTitle>
                    <DialogDescription>
                        {connected
                            ? 'No nano may use it yet. Pick who may.'
                            : 'Do this in a terminal on that computer, as the user whose files your nanos should work with.'}
                    </DialogDescription>
                </DialogHeader>
                {connected ? (
                    <DialogFooter>
                        <Button onClick={() => onPick(connected.id)}>Pick nanos</Button>
                    </DialogFooter>
                ) : (
                    <Steps version={version} />
                )}
            </DialogContent>
        </Dialog>
    );
}

function Steps({ version }: { version: string }) {
    const [system, setSystem] = useState<System>('macos');

    return (
        <div className="space-y-5">
            <Segments label="System" value={system} options={SYSTEMS} onChange={setSystem} />
            <ol className="space-y-5">
                <Step title="1. Download the program">
                    <CopyLine label="Download" text={downloadCommand(system, version)} />
                </Step>
                <Step title="2. Connect it, and type in the code">
                    <CopyLine
                        label="Connect"
                        text={`${PROGRAM} connect ${globalThis.location.origin}`}
                    />
                    <p className="text-body-sm text-muted-foreground">
                        It has to reach Nanocrew at this address.
                        {globalThis.location.protocol === 'http:' &&
                            ' This one isn’t encrypted, so do this only in a network you trust.'}
                    </p>
                    <Code />
                </Step>
                <Step title="3. Start it">
                    <CopyLine label="Start with every login" text={`${PROGRAM} install`} />
                    <CopyLine label="Or only until you close it" text={`${PROGRAM} run`} />
                </Step>
            </ol>
        </div>
    );
}

function Step({ title, children }: { title: string; children: ReactNode }) {
    return (
        <li className="space-y-2">
            <p className="text-body font-medium">{title}</p>
            {children}
        </li>
    );
}

/** Get a code, which is never a prop. */
function Code() {
    const { post, processing, response } = useHttp<Record<string, never>, { code: string }>({});
    const [problem, setProblem] = useState<string>();

    function offer() {
        setProblem(undefined);
        post('/settings/my-computers/codes').catch(() =>
            setProblem('That didn’t work. Check your connection and try again.'),
        );
    }

    return (
        <div className="space-y-2">
            {response && (
                <div role="status" className="space-y-2">
                    <CopyLine label="Code" text={response.code} />
                    <p className="text-body-sm text-muted-foreground">
                        It works once, for 10 minutes. Type it in only on your own computer.
                    </p>
                </div>
            )}
            <Button variant="outline" size="sm" disabled={processing} onClick={offer}>
                {response ? 'Get a new code' : 'Get a code'}
            </Button>
            <Problem text={problem} />
        </div>
    );
}
