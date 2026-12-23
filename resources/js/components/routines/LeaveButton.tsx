import { ArrowLeftIcon } from 'lucide-react';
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
    /** Whether leaving loses something, so it asks first. */
    unsaved: boolean;
    onLeave: () => void;
}

/** The way back to the list of routines. */
export default function LeaveButton({ unsaved, onLeave }: Props) {
    const [isAsking, setIsAsking] = useState(false);
    const leave = () => (unsaved ? setIsAsking(true) : onLeave());

    return (
        <AlertDialog open={isAsking} onOpenChange={setIsAsking}>
            <Button variant="ghost" size="sm" className="-ml-2.5" onClick={leave}>
                <ArrowLeftIcon /> All routines
            </Button>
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
    );
}
