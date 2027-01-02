import { PlusIcon } from 'lucide-react';
import { useState } from 'react';

import Field from '@/components/Field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { today } from '@/lib/ends';
import { takeFocus } from '@/lib/focus';

interface Props {
    value: string;
    error?: string;
    onChange: (value: string) => void;
}

/** The day a key ends, for a service that doesn't say so itself. Most keys have none, so it only shows when asked for. */
export default function EndField({ value, error, onChange }: Props) {
    const [open, setOpen] = useState(false);

    if (!open && !value && !error) {
        return (
            <Button
                type="button"
                variant="ghost"
                size="sm"
                className="-ml-2.5 text-muted-foreground"
                onClick={() => setOpen(true)}
            >
                <PlusIcon />
                Add an end date
            </Button>
        );
    }

    return (
        <Field label="Ends on" hint="You’re reminded a week before." error={error}>
            {(control) => (
                <Input
                    {...control}
                    ref={open ? takeFocus : undefined}
                    type="date"
                    className="w-44"
                    value={value}
                    min={today()}
                    onChange={(event) => onChange(event.target.value)}
                />
            )}
        </Field>
    );
}
