import { useRef, useState } from 'react';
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
    /** What will happen, or be lost. */
    children: ReactNode;
    /** What the button that goes ahead says. */
    action: string;
    /** How the button looks. Only something that can't be undone is destructive. */
    variant?: 'destructive' | 'default' | 'outline';
    size?: 'default' | 'sm';
    disabled?: boolean;
    onConfirm: () => void;
}

/** A button for something that needs a moment's thought, so it asks first. */
export default function ConfirmButton({
    label,
    title,
    children,
    action,
    variant = 'destructive',
    size,
    disabled,
    onConfirm,
}: Props) {
    const [open, setOpen] = useState(false);
    const cancel = useRef<HTMLButtonElement>(null);

    return (
        <AlertDialog open={open} onOpenChange={setOpen}>
            <AlertDialogTrigger
                render={
                    <Button
                        variant={variant === 'destructive' ? 'destructive-secondary' : variant}
                        size={size}
                        disabled={disabled}
                    />
                }
            >
                {label}
            </AlertDialogTrigger>
            {/* Not a link in the text... */}
            <AlertDialogContent initialFocus={cancel}>
                <AlertDialogHeader>
                    <AlertDialogTitle className="break-words">{title}</AlertDialogTitle>
                    <AlertDialogDescription>{children}</AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                    <AlertDialogCancel ref={cancel}>Cancel</AlertDialogCancel>
                    <AlertDialogAction
                        variant={variant === 'destructive' ? 'destructive' : 'default'}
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
