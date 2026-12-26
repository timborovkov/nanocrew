import { router } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ConfirmButton from '@/components/ConfirmButton';
import { Button } from '@/components/ui/button';
import { ifOffline, inBackground } from '@/lib/saves';

interface Props {
    /** Where the setup is, to delete it. */
    url: string;
    /** Whether there's one already. */
    isSetUp: boolean;
    processing: boolean;
    /** What the button to save says. */
    save?: string;
    /** What the button to remove says, such as "Remove Slack". */
    remove: string;
    /** What it asks then, if that isn't the same. */
    question?: string;
    onProblem: (problem?: string) => void;
    /** What comes of removing it. */
    children: ReactNode;
}

/** Save how an app is set up for everyone, or remove it. */
export default function SetupButtons({
    url,
    isSetUp,
    processing,
    save = 'Save',
    remove,
    question,
    onProblem,
    children,
}: Props) {
    return (
        <div className="flex flex-wrap gap-2">
            <Button type="submit" variant={isSetUp ? 'outline' : 'default'} disabled={processing}>
                {save}
            </Button>
            {isSetUp && (
                <ConfirmButton
                    label={remove}
                    title={question ?? `${remove}?`}
                    action={remove}
                    disabled={processing}
                    onConfirm={() =>
                        router.delete(url, {
                            ...inBackground,
                            ...ifOffline(onProblem),
                            onStart: () => onProblem(undefined),
                        })
                    }
                >
                    {children}
                </ConfirmButton>
            )}
        </div>
    );
}
