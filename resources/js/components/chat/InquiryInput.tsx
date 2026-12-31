import { useId } from 'react';

import Choice from '@/components/Choice';
import Field from '@/components/Field';
import SwitchField from '@/components/SwitchField';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { reveal } from '@/lib/reveal';
import type { InquiryField } from '@/lib/types';

interface Props {
    field: InquiryField;
    values: string[];
    onChange: (values: string[]) => void;
}

const NOTHING = { value: '', label: 'Choose one' };

/** One field of what a server asks. */
export default function InquiryInput({ field, values, onChange }: Props) {
    const label = `${reveal(field.label)}${field.required ? '' : ' (optional)'}`;
    const hint = field.hint ? reveal(field.hint) : undefined;
    const [value = ''] = values;

    switch (field.kind) {
        case 'yes_no':
            return (
                <SwitchField
                    label={reveal(field.label)}
                    hint={hint ?? ''}
                    checked={value === 'true'}
                    onChange={(checked) => onChange([String(checked)])}
                />
            );
        case 'several':
            return (
                <Several
                    label={label}
                    hint={hint}
                    options={field.options}
                    values={values}
                    onChange={onChange}
                />
            );
        case 'one': {
            const options = field.options.map((option) => ({
                ...option,
                label: reveal(option.label),
            }));

            return (
                <Field label={label} hint={hint}>
                    {(control) => (
                        <Choice
                            {...control}
                            value={value}
                            options={[NOTHING, ...options]}
                            onChange={(next) => onChange([next])}
                        />
                    )}
                </Field>
            );
        }
        default:
            return (
                <Field label={label} hint={hint}>
                    {(control) => (
                        <Input
                            {...control}
                            required={field.required}
                            inputMode={field.kind === 'number' ? 'decimal' : undefined}
                            autoComplete="off"
                            value={value}
                            onChange={(event) => onChange([event.target.value])}
                        />
                    )}
                </Field>
            );
    }
}

interface SeveralProps extends Pick<Props, 'values' | 'onChange'> {
    label: string;
    hint: string | undefined;
    options: { value: string; label: string }[];
}

function Several({ label, hint, options, values, onChange }: SeveralProps) {
    const id = useId();
    const picked = new Set(values);

    return (
        <fieldset aria-describedby={hint ? `${id}-note` : undefined}>
            <legend className="mb-2 text-body font-medium">{label}</legend>
            <div className="grid gap-3">
                {options.map((option, index) => (
                    <div key={option.value} className="flex items-center gap-2">
                        <Checkbox
                            id={`${id}-${index}`}
                            checked={picked.has(option.value)}
                            onCheckedChange={(checked) =>
                                onChange(
                                    checked
                                        ? [...values, option.value]
                                        : values.filter((value) => value !== option.value),
                                )
                            }
                        />
                        <Label htmlFor={`${id}-${index}`}>{reveal(option.label)}</Label>
                    </div>
                ))}
            </div>
            {hint && (
                <p id={`${id}-note`} className="mt-2 text-body-sm text-muted-foreground">
                    {hint}
                </p>
            )}
        </fieldset>
    );
}
