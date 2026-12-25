import Field from '@/components/Field';
import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
    SelectValue,
} from '@/components/ui/select';
import type { Member } from '@/lib/types';

interface Props {
    crew: Member[];
    nanoId: number | null;
    hint?: string;
    error?: string;
    onPick: (nanoId: number) => void;
}

/** Who answers what someone writes from outside the app. */
export default function NanoSelect({ crew, nanoId, hint, error, onPick }: Props) {
    const names = Object.fromEntries(crew.map(({ id, name }) => [String(id), name]));
    // One that was archived or deleted since can't answer...
    const picked = nanoId !== null && String(nanoId) in names ? String(nanoId) : null;

    return (
        <Field
            label="Who answers"
            hint={picked ? hint : 'Nobody answers until you pick a nano.'}
            error={error}
        >
            {(control) => (
                <Select
                    items={names}
                    value={picked}
                    onValueChange={(next) => next && onPick(Number(next))}
                >
                    <SelectTrigger {...control} className="w-full">
                        <SelectValue placeholder="Pick a nano" />
                    </SelectTrigger>
                    <SelectContent>
                        {crew.map(({ id, name }) => (
                            <SelectItem key={id} value={String(id)}>
                                {name}
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>
            )}
        </Field>
    );
}
