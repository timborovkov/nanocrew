import { useId } from 'react';

import { segment, segments } from '@/components/ui/segment-variants';
import { cn } from '@/lib/utils';

interface Props<T extends string> {
    label: string;
    /** Can be none of the options, and then none is on. */
    value: T;
    options: { value: T; label: string }[];
    onChange: (value: T) => void;
}

/** A choice between a few ways to look at something, all in sight. */
export default function Segments<T extends string>({ label, value, options, onChange }: Props<T>) {
    const name = useId();

    return (
        <fieldset className="min-w-0 max-w-full overflow-x-auto">
            <legend className="sr-only">{label}</legend>
            <div className={segments}>
                {options.map((option) => (
                    <label
                        key={option.value}
                        className={cn(
                            segment,
                            'relative has-checked:bg-background has-checked:text-foreground has-focus-visible:ring-2 has-focus-visible:ring-ring has-focus-visible:ring-inset',
                        )}
                    >
                        <input
                            type="radio"
                            name={name}
                            className="sr-only"
                            checked={option.value === value}
                            onChange={() => onChange(option.value)}
                        />
                        {option.label}
                    </label>
                ))}
            </div>
        </fieldset>
    );
}
