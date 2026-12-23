import Choice from '@/components/Choice';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Textarea } from '@/components/ui/textarea';
import type { LinkOption, ListField } from '@/lib/records';
import { reveal } from '@/lib/reveal';

interface Props {
    field: ListField;
    /** For a link: what it can lead to. */
    picks: LinkOption[];
    value: string;
    id: string;
    'aria-invalid': boolean;
    'aria-describedby': string | undefined;
    onChange: (value: string) => void;
}

/** What someone types or picks for one field. The server reads all of it as text. */
export default function RecordInput({ field, picks, value, onChange, ...control }: Props) {
    switch (field.kind) {
        case 'yes_no':
            return (
                <Checkbox
                    {...control}
                    className="block"
                    checked={value === 'yes'}
                    onCheckedChange={(on) => onChange(on ? 'yes' : 'no')}
                />
            );
        case 'choice':
        case 'link':
            return (
                <Choice
                    {...control}
                    value={value}
                    options={[{ value: '', label: 'None' }, ...optionsOf(field, picks, value)]}
                    onChange={onChange}
                />
            );
        case 'text':
            return (
                <Textarea
                    {...control}
                    rows={1}
                    className="min-h-8"
                    value={value}
                    maxLength={2000}
                    onChange={(event) => onChange(event.target.value)}
                />
            );
        default:
            return (
                <Input
                    {...control}
                    type={field.kind === 'date' ? 'date' : 'text'}
                    inputMode={field.kind === 'date' ? undefined : 'decimal'}
                    autoComplete="off"
                    value={value}
                    onChange={(event) => onChange(event.target.value)}
                />
            );
    }
}

function optionsOf(field: ListField, picks: LinkOption[], value: string) {
    if (field.kind === 'link') {
        return picks.map(({ id, title }) => ({ value: String(id), label: reveal(title) }));
    }

    // One that was taken away since still says what it is...
    const choices = value && !field.choices.includes(value) ? [value] : [];

    return [...field.choices, ...choices].map((choice) => ({
        value: choice,
        label: reveal(choice),
    }));
}
