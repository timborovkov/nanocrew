import { useId } from 'react';
import type { ReactNode } from 'react';

import { Label } from '@/components/ui/label';

interface Props {
    label: string;
    hint?: string;
    error?: string;
    children: (control: ControlProps) => ReactNode;
}

interface ControlProps {
    id: string;
    'aria-invalid': boolean;
    'aria-describedby': string | undefined;
}

/** A labelled form control. Spread the given props on the control, so its error is read out. */
export default function Field({ label, hint, error, children }: Props) {
    const id = useId();
    const note = error ?? hint;

    return (
        <div className="space-y-1.5">
            <Label htmlFor={id}>{label}</Label>
            {children({
                id,
                'aria-invalid': Boolean(error),
                'aria-describedby': note ? `${id}-note` : undefined,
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
