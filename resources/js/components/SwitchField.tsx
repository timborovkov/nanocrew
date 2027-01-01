import { useId } from 'react';
import type { ReactNode } from 'react';

import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';

interface Props {
    label: string;
    hint: ReactNode;
    error?: string;
    checked: boolean;
    disabled?: boolean;
    onChange: (checked: boolean) => void;
}

/** A switch with its label in front and what it does below. */
export default function SwitchField({ label, hint, error, checked, disabled, onChange }: Props) {
    const id = useId();

    return (
        <div className="flex items-start justify-between gap-4">
            <div className="space-y-1">
                <Label htmlFor={id} className="leading-snug">
                    {label}
                </Label>
                <p
                    id={`${id}-note`}
                    role={error ? 'alert' : undefined}
                    className={`text-body-sm ${error ? 'text-destructive' : 'text-muted-foreground'}`}
                >
                    {error ?? hint}
                </p>
            </div>
            <Switch
                id={id}
                aria-describedby={`${id}-note`}
                checked={checked}
                disabled={disabled}
                onCheckedChange={onChange}
            />
        </div>
    );
}
