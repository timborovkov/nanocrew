// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { ChevronLeftIcon } from 'lucide-react';
import { useState } from 'react';

import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';

interface Props {
    /** Whether there's something to lose, so it asks first. */
    unsaved: boolean;
    onLeave: () => void;
}

/** Goes back to the list of routines. */
export default function LeaveButton({ unsaved, onLeave }: Props) {
    const [asking, setAsking] = useState(false);

    return (
        <>
            <Button
                variant="ghost"
                size="sm"
                onClick={() => (unsaved ? setAsking(true) : onLeave())}
            >
                <ChevronLeftIcon /> All routines
            </Button>
            <AlertDialog open={asking} onOpenChange={setAsking}>
                <AlertDialogContent>
                    <AlertDialogHeader>
                        <AlertDialogTitle>Discard unsaved changes?</AlertDialogTitle>
                        <AlertDialogDescription>
                            What you changed here isn’t saved yet.
                        </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                        <AlertDialogCancel>Keep editing</AlertDialogCancel>
                        <AlertDialogAction variant="destructive" onClick={onLeave}>
                            Discard
                        </AlertDialogAction>
                    </AlertDialogFooter>
                </AlertDialogContent>
            </AlertDialog>
        </>
    );
}
