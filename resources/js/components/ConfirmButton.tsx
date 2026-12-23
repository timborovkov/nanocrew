import { useState } from 'react';
import type { ReactNode } from 'react';

import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Button } from '@/components/ui/button';

interface Props {
    label: string;
    title: string;
    /** What will be lost. */
    children: ReactNode;
    /** What the button that goes ahead says. */
    action: string;
    size?: 'default' | 'sm';
    disabled?: boolean;
    /** Whether it can be undone after all. */
    safe?: boolean;
    onConfirm: () => void;
}

/** A button for something that can't be undone, so it asks first. */
export default function ConfirmButton({
    label,
    title,
    children,
    action,
    size,
    disabled,
    safe = false,
    onConfirm,
}: Props) {
    const [open, setOpen] = useState(false);

    return (
        <AlertDialog open={open} onOpenChange={setOpen}>
            <AlertDialogTrigger
                render={
                    <Button
                        variant={safe ? 'secondary' : 'destructive-secondary'}
                        size={size}
                        disabled={disabled}
                    />
                }
            >
                {label}
            </AlertDialogTrigger>
            <AlertDialogContent>
                <AlertDialogHeader>
                    <AlertDialogTitle className="break-words">{title}</AlertDialogTitle>
                    <AlertDialogDescription>{children}</AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant={safe ? 'default' : 'destructive'}
                        onClick={() => {
                            setOpen(false);
                            onConfirm();
                        }}
                    >
                        {action}
                    </AlertDialogAction>
                </AlertDialogFooter>
            </AlertDialogContent>
        </AlertDialog>
    );
}
