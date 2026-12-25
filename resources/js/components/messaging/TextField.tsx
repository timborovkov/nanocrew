import Field from '@/components/Field';
import { Input } from '@/components/ui/input';

interface TextProps {
    label: string;
    value: string;
    hint?: string;
    error?: string;
    type?: 'email' | 'tel';
    inputMode?: 'numeric';
    required?: boolean;
    onChange: (value: string) => void;
}

/** A line to fill in when setting up an app. */
export default function TextField({
    label,
    hint,
    error,
    required = true,
    onChange,
    ...input
}: TextProps) {
    return (
        <Field label={label} hint={hint} error={error}>
            {(control) => (
                <Input
                    {...control}
                    {...input}
                    autoComplete="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    maxLength={250}
                    required={required}
                    onChange={(event) => onChange(event.target.value)}
                />
            )}
        </Field>
    );
}
