import { router } from '@inertiajs/react';
import { useState } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import Problem from '@/components/Problem';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { amountOf } from '@/lib/artifact-data';
import type { ArtifactData } from '@/lib/artifact-data';
import { restartArtifact } from '@/lib/frames';
import { inBackground, orSay } from '@/lib/saves';

interface Props {
    data: ArtifactData;
    /** Whether this person may delete what everyone shares. */
    mayManage: boolean;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** What an artifact remembers, for whom, and how to delete it. */
export default function SavedDataDialog({ data, mayManage, open, onOpenChange }: Props) {
    const [error, setError] = useState<string>();
    const url = `/pages/${data.page}/data`;

    const remove = (address: string) =>
        router.delete(address, {
            ...inBackground,
            ...orSay(setError),
            onStart: () => setError(undefined),
            // It may still have on screen what's gone, and would save that again...
            onSuccess: restartArtifact,
        });

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent>
                <DialogHeader>
                    <DialogTitle>Saved data</DialogTitle>
                    <DialogDescription>
                        What this artifact remembers. It stays when there’s a new version, and goes
                        when you delete the artifact.
                    </DialogDescription>
                </DialogHeader>
                <Part
                    title="For everyone in this space"
                    about="People here and your nanos can read and change it."
                    entries={data.shared}
                    question="Delete the shared data?"
                    warning="It’s gone for everyone, and you can’t undo it."
                    onDelete={mayManage ? () => remove(url) : undefined}
                />
                <Part
                    title="Only for you"
                    about="Nobody else gets to see it, and no nano."
                    entries={data.mine}
                    question="Delete your own data?"
                    warning="This artifact starts afresh for you. You can’t undo it."
                    onDelete={() => remove(`${url}/mine`)}
                />
                <Problem text={error} />
            </DialogContent>
        </Dialog>
    );
}

interface PartProps {
    title: string;
    about: string;
    entries: ArtifactData['shared'];
    question: string;
    warning: string;
    onDelete?: () => void;
}

function Part({ title, about, entries, question, warning, onDelete }: PartProps) {
    return (
        <div className="flex items-start justify-between gap-4">
            <div className="min-w-0 space-y-1">
                <h3 className="text-body font-medium">{title}</h3>
                <p className="text-body-sm text-muted-foreground">{about}</p>
                <p className="text-body-sm text-muted-foreground tabular-nums">
                    {amountOf(entries)}
                </p>
            </div>
            {onDelete && Object.keys(entries).length > 0 && (
                <ConfirmButton
                    label="Delete"
                    title={question}
                    action="Delete it"
                    size="sm"
                    onConfirm={onDelete}
                >
                    {warning}
                </ConfirmButton>
            )}
        </div>
    );
}
