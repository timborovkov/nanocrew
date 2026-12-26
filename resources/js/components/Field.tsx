import { CheckIcon } from 'lucide-react';
import { useId } from 'react';
import type { ReactNode } from 'react';

import { Label } from '@/components/ui/label';

interface Props {
    label: string;
    hint?: string;
    error?: string;
    /** Says beside the label that there is one already, for what's never shown again. */
    saved?: boolean;
    children: (control: ControlProps) => ReactNode;
}

interface ControlProps {
    id: string;
    'aria-invalid': boolean;
    'aria-describedby': string | undefined;
}

/** A labelled form control. Spread the given props on the control, so its error is read out. */
export default function Field({ label, hint, error, saved = false, children }: Props) {
    const id = useId();
    const note = error ?? hint;
    const describedBy = [saved && `${id}-saved`, note && `${id}-note`].filter(Boolean).join(' ');

    return (
        <div className="space-y-1.5">
            <div className="flex flex-wrap items-center gap-x-2">
                <Label htmlFor={id}>{label}</Label>
                {saved && (
                    <span
                        id={`${id}-saved`}
                        className="inline-flex items-center gap-1 text-body-sm text-status-working"
                    >
                        <CheckIcon aria-hidden className="size-3.5" />
                        Saved
                    </span>
                )}
            </div>
            {children({
                id,
                'aria-invalid': Boolean(error),
                'aria-describedby': describedBy || undefined,
            })}
            {note && (
                <p
                    id={`${id}-note`}
                    role={error ? 'alert' : undefined}
                    className={`text-body-sm ${error ? 'text-destructive' : 'text-muted-foreground'}`}
                >
                    {note}
                </p>
            )}
        </div>
    );
}
