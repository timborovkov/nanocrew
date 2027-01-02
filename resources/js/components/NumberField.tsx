import Field from '@/components/Field';
import { Input } from '@/components/ui/input';

interface Props {
    label: string;
    hint?: string;
    value: number;
    error?: string;
    min: number;
    max: number;
    onChange: (value: number) => void;
}

/** A whole number with a limit to both sides. */
export default function NumberField({ label, hint, value, error, min, max, onChange }: Props) {
    return (
        <Field label={label} hint={hint} error={error}>
            {(control) => (
                <Input
                    {...control}
                    type="number"
                    // Empty while someone types another one...
                    value={Number.isNaN(value) ? '' : value}
                    min={min}
                    max={max}
                    required
                    onChange={(event) => onChange(event.target.valueAsNumber)}
                />
            )}
        </Field>
    );
}
