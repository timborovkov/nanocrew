import { router } from '@inertiajs/react';
import { useState } from 'react';

import Problem from '@/components/Problem';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { amountOf, holdSaves } from '@/lib/artifact-data';
import type { ArtifactData } from '@/lib/artifact-data';
import { restartArtifact } from '@/lib/frames';
import { inBackground, orSay } from '@/lib/saves';

type Scope = 'shared' | 'mine';

const PARTS = {
    shared: {
        title: 'For everyone who has it',
        about: 'People in this space and your nanos can read and change it. Guests can read it, and change it if you let them.',
        question: 'Delete what everyone shares?',
        warning: 'It’s gone for everyone, guests too, and you can’t undo it.',
        path: 'data',
    },
    mine: {
        title: 'Only for you',
        about: 'Nobody else gets to see it, and no nano.',
        question: 'Delete what’s only for you?',
        warning: 'This artifact starts afresh for you, and you can’t undo it.',
        path: 'data/mine',
    },
} as const;

interface Props {
    data: ArtifactData;
    /** Whether this person may delete what everyone shares. */
    mayManage: boolean;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

/** What an artifact remembers, for whom, and how to delete it. */
export default function SavedDataDialog({ data, mayManage, open, onOpenChange }: Props) {
    // It asks in the same dialog, because a second one would cover this one's text...
    const [asked, setAsked] = useState<Scope>();
    const [isAsking, setIsAsking] = useState(false);
    const [error, setError] = useState<string>();

    const ask = (scope: Scope) => {
        setAsked(scope);
        setIsAsking(true);
    };
    const remove = async (scope: Scope) => {
        setIsAsking(false);
        setError(undefined);
        const saves = await holdSaves(data.page);
        router.delete(`/pages/${data.page}/${PARTS[scope].path}`, {
            ...inBackground,
            ...orSay(setError),
            // It may still have on screen what's gone, and would save that again...
            onSuccess: () => {
                saves.forget(scope);
                restartArtifact();
            },
            onFinish: () => saves.release(),
        });
    };

    return (
        <Dialog
            open={open}
            onOpenChange={onOpenChange}
            onOpenChangeComplete={(isOpen) => {
                if (!isOpen) {
                    setIsAsking(false);
                    setAsked(undefined);
                }
            }}
        >
            <DialogContent>
                {isAsking && asked ? (
                    <>
                        <DialogHeader>
                            <DialogTitle>{PARTS[asked].question}</DialogTitle>
                            <DialogDescription>{PARTS[asked].warning}</DialogDescription>
                        </DialogHeader>
                        <DialogFooter>
                            <Button
                                ref={focus}
                                variant="outline"
                                onClick={() => setIsAsking(false)}
                            >
                                Cancel
                            </Button>
                            <Button variant="destructive" onClick={() => void remove(asked)}>
                                Delete it
                            </Button>
                        </DialogFooter>
                    </>
                ) : (
                    <>
                        <DialogHeader>
                            <DialogTitle>Saved data</DialogTitle>
                            <DialogDescription>
                                What this artifact remembers. It stays when there’s a new version,
                                and goes when you delete the artifact.
                            </DialogDescription>
                        </DialogHeader>
                        <Part
                            scope="shared"
                            entries={data.shared}
                            mayDelete={mayManage}
                            wasAsked={asked === 'shared'}
                            onDelete={ask}
                        />
                        <Part
                            scope="mine"
                            entries={data.mine}
                            mayDelete
                            wasAsked={asked === 'mine'}
                            onDelete={ask}
                        />
                        <Problem text={error} />
                    </>
                )}
            </DialogContent>
        </Dialog>
    );
}

interface PartProps {
    scope: Scope;
    entries: ArtifactData['shared'];
    mayDelete: boolean;
    /** Whether they just thought better of it, so the keyboard goes on from here. */
    wasAsked: boolean;
    onDelete: (scope: Scope) => void;
}

function Part({ scope, entries, mayDelete, wasAsked, onDelete }: PartProps) {
    const { title, about } = PARTS[scope];

    return (
        <div className="flex items-start justify-between gap-4">
            <div className="min-w-0 space-y-1">
                <h3 className="text-body font-medium">{title}</h3>
                <p className="text-body-sm text-muted-foreground">{about}</p>
                <p className="text-body-sm text-muted-foreground tabular-nums">
                    {amountOf(entries)}
                </p>
            </div>
            {mayDelete && Object.keys(entries).length > 0 && (
                <Button
                    ref={wasAsked ? focus : undefined}
                    variant="destructive-secondary"
                    size="sm"
                    aria-label={`Delete: ${title}`}
                    onClick={() => onDelete(scope)}
                >
                    Delete
                </Button>
            )}
        </div>
    );
}

function focus(button: HTMLButtonElement | null) {
    button?.focus();
}
